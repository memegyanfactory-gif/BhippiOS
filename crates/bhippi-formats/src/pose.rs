//! Posing a model at a moment of one of its clips: each bone's transform
//! from its keys (linear, rotations by shortest-path slerp), world
//! transforms down the bone tree, then the skinned meshes' vertices.
//! Pure CPU code, shared by the viewer and the tests.

use crate::model::{self, Bone, Clip, Mesh, Model, MorphChannel, Track};

type M4 = [[f32; 4]; 4];
/// A posed mesh: positions and normals.
pub type Posed = (Vec<[f32; 3]>, Vec<[f32; 3]>);

/// Every bone's world transform at `time` seconds of `clip` (`None`: at
/// rest), with the model's root conversion applied.
pub fn bone_worlds(model: &Model, clip: Option<&Clip>, time: f32) -> Vec<M4> {
    bones_at(&model.bones, &model.root, clip, time)
}

/// [`bone_worlds`] for a skeleton kept without its model.
pub fn bones_at(bones: &[Bone], root: &M4, clip: Option<&Clip>, time: f32) -> Vec<M4> {
    let mut local: Vec<M4> = bones.iter().map(|b| b.rest).collect();
    if let Some(clip) = clip {
        for track in &clip.tracks {
            if let Some(slot) = local.get_mut(track.bone) {
                *slot = sample(track, time);
            }
        }
    }
    let mut world: Vec<M4> = Vec::with_capacity(local.len());
    for (i, bone) in bones.iter().enumerate() {
        let w = match bone.parent {
            // Parents come first (checked when the model is finished).
            Some(p) if bone.inherit && p < i => model::mul(&world[p], &local[i]),
            _ => local[i],
        };
        world.push(w);
    }
    world.iter().map(|w| model::mul(root, w)).collect()
}

/// Every blend-shape channel's weight at `time` seconds of `clip`: its
/// track's value, else its weight at rest.
pub fn channel_weights(model: &Model, clip: Option<&Clip>, time: f32) -> Vec<f32> {
    weights_at(&model.morph_channels, clip, time)
}

/// [`channel_weights`] for channels kept without their model.
pub fn weights_at(channels: &[MorphChannel], clip: Option<&Clip>, time: f32) -> Vec<f32> {
    let mut out: Vec<f32> = channels.iter().map(|c| c.weight).collect();
    for track in clip.iter().flat_map(|c| c.weights.iter()) {
        if let Some(slot) = out.get_mut(track.channel) {
            *slot = sample_scalar(&track.times, &track.weights, time);
        }
    }
    out
}

/// A mesh as posed: its blend shapes at the channel `weights` (from
/// [`channel_weights`]), then its skin for the bone `worlds`. `None`
/// when it stays as read (no skin, no blend shape in use).
pub fn pose_mesh(mesh: &Mesh, worlds: &[M4], weights: &[f32]) -> Option<Posed> {
    let Some((positions, mut normals)) = morph_mesh(mesh, weights) else {
        return skin_mesh(mesh, worlds);
    };
    match &mesh.skin {
        Some(skin) => Some(skin_points(mesh, skin, &positions, &normals, worlds)),
        None => {
            if normals.len() != positions.len() {
                normals = model::smooth_normals(&positions, &mesh.indices);
            }
            Some((positions, normals))
        }
    }
}

/// A mesh with its blend shapes at the channel `weights`, before its skin
/// moves it (in bind space when it has one). `None` when no shape is in
/// use. The normals may be empty, as the mesh's own may be.
pub fn morph_mesh(mesh: &Mesh, weights: &[f32]) -> Option<Posed> {
    let in_use = mesh.morphs.iter().any(|m| weights.get(m.channel).is_some_and(|&w| w != 0.0));
    if !in_use {
        return None;
    }
    let (base_p, base_n) = match &mesh.skin {
        Some(s) => (&s.bind_positions, &s.bind_normals),
        None => (&mesh.positions, &mesh.normals),
    };
    let mut positions = base_p.clone();
    let mut normals = base_n.clone();
    let mut normals_moved = false;
    for morph in &mesh.morphs {
        let w = weights.get(morph.channel).copied().unwrap_or(0.0);
        if w == 0.0 {
            continue;
        }
        let at: Vec<f32> = morph.shapes.iter().map(|s| s.at).collect();
        for (shape, k) in morph.shapes.iter().zip(in_between(&at, w)) {
            if k == 0.0 {
                continue;
            }
            for (j, &v) in shape.indices.iter().enumerate() {
                let v = v as usize;
                if let Some(p) = positions.get_mut(v) {
                    let d = shape.positions[j];
                    *p = [p[0] + d[0] * k, p[1] + d[1] * k, p[2] + d[2] * k];
                }
                if let (Some(n), Some(d)) = (normals.get_mut(v), shape.normals.get(j)) {
                    *n = [n[0] + d[0] * k, n[1] + d[1] * k, n[2] + d[2] * k];
                    normals_moved = true;
                }
            }
        }
    }
    if normals_moved {
        for n in &mut normals {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l > 1e-12 {
                *n = [n[0] / l, n[1] / l, n[2] / l];
            }
        }
    }
    Some((positions, normals))
}

/// How much each in-between shape counts at channel weight `w`, for shapes
/// reached fully at `at` (sorted): between the two nearest (an implicit
/// zero shape at 0), extrapolated past the last two (as ufbx does).
pub fn in_between(at: &[f32], w: f32) -> Vec<f32> {
    let n = at.len();
    let mut out = vec![0.0; n];
    if n == 0 {
        return out;
    }
    let last_negative = at.iter().rposition(|&a| a < 0.0);
    let value = |k: Option<usize>| k.map_or(0.0, |i| at[i]);
    let (mut prev, mut next): (Option<usize>, Option<usize>) = (None, None);
    if w > 0.0 {
        if let Some(l) = last_negative {
            prev = Some(l);
        }
        let first = last_negative.map_or(0, |l| l + 1);
        for (i, &a) in at.iter().enumerate().skip(first) {
            prev = next;
            next = Some(i);
            if a > w {
                break;
            }
        }
    } else {
        let first = last_negative.map_or(0, |l| l + 1);
        if first < n {
            prev = Some(first);
        }
        if let Some(l) = last_negative {
            for i in (0..=l).rev() {
                prev = next;
                next = Some(i);
                if at[i] < w {
                    break;
                }
            }
        }
    }
    let delta = value(next) - value(prev);
    if delta != 0.0 {
        let t = (w - value(prev)) / delta;
        if let Some(p) = prev {
            out[p] = 1.0 - t;
        }
        if let Some(q) = next {
            out[q] = t;
        }
    }
    out
}

/// A value of linear keys at `time` (clamped to its keys).
fn sample_scalar(times: &[f32], values: &[f32], time: f32) -> f32 {
    let last = times.len() - 1;
    if time <= times[0] {
        return values[0];
    }
    if time >= times[last] {
        return values[last];
    }
    let b = times.partition_point(|&t| t <= time).min(last);
    let a = b - 1;
    let span = times[b] - times[a];
    let f = if span > 0.0 { (time - times[a]) / span } else { 0.0 };
    values[a] + (values[b] - values[a]) * f
}

/// A skinned mesh's positions and normals for the given bone worlds
/// (from [`bone_worlds`]); `None` for a mesh without a skin.
pub fn skin_mesh(mesh: &Mesh, worlds: &[M4]) -> Option<Posed> {
    let skin = mesh.skin.as_ref()?;
    Some(skin_points(mesh, skin, &skin.bind_positions, &skin.bind_normals, worlds))
}

/// Skins the given bind-space points and normals.
fn skin_points(
    mesh: &Mesh,
    skin: &model::Skin,
    bind_positions: &[[f32; 3]],
    bind_normals: &[[f32; 3]],
    worlds: &[M4],
) -> Posed {
    let joint: Vec<M4> = skin
        .bones
        .iter()
        .zip(&skin.inverse_bind)
        .map(|(&b, ib)| model::mul(worlds.get(b).unwrap_or(&model::IDENTITY), ib))
        .collect();
    // Each joint as translation, rotation and scale, for dual-quaternion skinning.
    let joint_trs: Vec<([f32; 3], [f32; 4], [f32; 3])> =
        if skin.dual_quaternion.iter().any(|&d| d > 0.0) {
            joint.iter().map(decompose).collect()
        } else {
            Vec::new()
        };
    let n = bind_positions.len();
    let mut positions = Vec::with_capacity(n);
    let mut normals = Vec::with_capacity(n);
    for v in 0..n {
        let dq = skin.dual_quaternion.get(v).copied().unwrap_or(0.0);
        let mut m = [[0.0f32; 4]; 4];
        let mut total = 0.0;
        let (mut q0, mut qe, mut qs) = ([0.0f32; 4], [0.0f32; 4], [0.0f32; 3]);
        let mut first: Option<[f32; 4]> = None;
        for k in 0..4 {
            let w = skin.weights[v][k];
            if w == 0.0 {
                continue;
            }
            let ji = usize::from(skin.joints[v][k]);
            let Some(j) = joint.get(ji) else { continue };
            total += w;
            if dq > 0.0 {
                // Dual quaternion of the joint (rotation kept on one hemisphere).
                let (t, mut r, s) = joint_trs[ji];
                let f = *first.get_or_insert(r);
                if f.iter().zip(&r).map(|(a, b)| a * b).sum::<f32>() < 0.0 {
                    r = r.map(|x| -x);
                }
                let half = [0.5 * t[0], 0.5 * t[1], 0.5 * t[2], 0.0];
                let e = mul_quat(half, r);
                for i in 0..4 {
                    q0[i] += r[i] * w;
                    qe[i] += e[i] * w;
                }
                for i in 0..3 {
                    qs[i] += s[i] * w;
                }
            }
            if dq < 1.0 {
                for (mc, jc) in m.iter_mut().zip(j) {
                    for (a, b) in mc.iter_mut().zip(jc) {
                        *a += (1.0 - dq) * w * b;
                    }
                }
            }
        }
        if total <= 0.0 {
            // No weights: the vertex stays where the root puts it.
            m = joint.first().copied().unwrap_or(model::IDENTITY);
        } else {
            if (total - 1.0).abs() > 1e-4 {
                let k = 1.0 / total;
                for c in m.iter_mut() {
                    for a in c.iter_mut() {
                        *a *= k;
                    }
                }
                q0 = q0.map(|x| x * k);
                qe = qe.map(|x| x * k);
                qs = qs.map(|x| x * k);
            }
            if dq > 0.0 {
                let len2 = q0.iter().map(|x| x * x).sum::<f32>();
                let rcp = 1.0 / len2.sqrt();
                let k2 = 2.0 * rcp * rcp;
                let rot = q0.map(|x| x * rcp);
                let t = [
                    k2 * (-qe[3] * q0[0] + qe[0] * q0[3] - qe[1] * q0[2] + qe[2] * q0[1]),
                    k2 * (-qe[3] * q0[1] + qe[0] * q0[2] + qe[1] * q0[3] - qe[2] * q0[0]),
                    k2 * (-qe[3] * q0[2] - qe[0] * q0[1] + qe[1] * q0[0] + qe[2] * q0[3]),
                ];
                let dqm = trs(t, rot, qs);
                if dq < 1.0 {
                    for (mc, dc) in m.iter_mut().zip(&dqm) {
                        for (a, b) in mc.iter_mut().zip(dc) {
                            *a += dq * b;
                        }
                    }
                } else {
                    m = dqm;
                }
            }
        }
        positions.push(model::transform_point(&m, bind_positions[v]));
        if let Some(nrm) = bind_normals.get(v) {
            normals.push(model::transform_dir(&m, *nrm));
        }
    }
    if normals.len() != positions.len() {
        normals = model::smooth_normals(&positions, &mesh.indices);
    }
    (positions, normals)
}

/// A track's transform at `time` (clamped to its keys).
pub fn sample(track: &Track, time: f32) -> M4 {
    let times = &track.times;
    let last = times.len() - 1;
    let (a, b, f) = if time <= times[0] {
        (0, 0, 0.0)
    } else if time >= times[last] {
        (last, last, 0.0)
    } else {
        let b = times.partition_point(|&t| t <= time).min(last);
        let a = b - 1;
        let span = times[b] - times[a];
        (a, b, if span > 0.0 { (time - times[a]) / span } else { 0.0 })
    };
    if !track.matrices.is_empty() {
        let (x, y) = (track.matrices[a], track.matrices[b]);
        let mut m = x;
        for (mc, (xc, yc)) in m.iter_mut().zip(x.iter().zip(&y)) {
            for (v, (p, q)) in mc.iter_mut().zip(xc.iter().zip(yc)) {
                *v = p + (q - p) * f;
            }
        }
        return m;
    }
    let lerp3 = |x: [f32; 3], y: [f32; 3]| {
        [x[0] + (y[0] - x[0]) * f, x[1] + (y[1] - x[1]) * f, x[2] + (y[2] - x[2]) * f]
    };
    let t = lerp3(track.translation[a], track.translation[b]);
    let s = lerp3(track.scale[a], track.scale[b]);
    let r = slerp(track.rotation[a], track.rotation[b], f);
    trs(t, r, s)
}

/// Translation × rotation (quaternion x, y, z, w) × scale, column-major.
pub fn trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> M4 {
    let [x, y, z, w] = normalize4(q);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz, wx, wy, wz) = (x * y, x * z, y * z, w * x, w * y, w * z);
    [
        [(1.0 - 2.0 * (yy + zz)) * s[0], 2.0 * (xy + wz) * s[0], 2.0 * (xz - wy) * s[0], 0.0],
        [2.0 * (xy - wz) * s[1], (1.0 - 2.0 * (xx + zz)) * s[1], 2.0 * (yz + wx) * s[1], 0.0],
        [2.0 * (xz + wy) * s[2], 2.0 * (yz - wx) * s[2], (1.0 - 2.0 * (xx + yy)) * s[2], 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

/// Splits a transform without shear into translation, rotation and scale.
pub fn decompose(m: &M4) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let t = [m[3][0], m[3][1], m[3][2]];
    let len = |c: &[f32; 4]| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    let mut s = [len(&m[0]), len(&m[1]), len(&m[2])];
    let det = m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
        - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
        + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2]);
    if det < 0.0 {
        s[0] = -s[0];
    }
    let col = |c: usize| {
        let k = if s[c].abs() > 1e-20 { 1.0 / s[c] } else { 0.0 };
        [m[c][0] * k, m[c][1] * k, m[c][2] * k]
    };
    let (c0, c1, c2) = (col(0), col(1), col(2));
    // Rotation matrix (rows r, columns c: m[c][r]) to quaternion.
    let (m00, m11, m22) = (c0[0], c1[1], c2[2]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let k = 0.5 / (trace + 1.0).sqrt();
        [(c1[2] - c2[1]) * k, (c2[0] - c0[2]) * k, (c0[1] - c1[0]) * k, 0.25 / k]
    } else if m00 > m11 && m00 > m22 {
        let k = 2.0 * (1.0 + m00 - m11 - m22).sqrt();
        [0.25 * k, (c1[0] + c0[1]) / k, (c2[0] + c0[2]) / k, (c1[2] - c2[1]) / k]
    } else if m11 > m22 {
        let k = 2.0 * (1.0 + m11 - m00 - m22).sqrt();
        [(c1[0] + c0[1]) / k, 0.25 * k, (c2[1] + c1[2]) / k, (c2[0] - c0[2]) / k]
    } else {
        let k = 2.0 * (1.0 + m22 - m00 - m11).sqrt();
        [(c2[0] + c0[2]) / k, (c2[1] + c1[2]) / k, 0.25 * k, (c0[1] - c1[0]) / k]
    };
    (t, normalize4(q), s)
}

pub fn mul_quat(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn normalize4(q: [f32; 4]) -> [f32; 4] {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l > 1e-20 && l.is_finite() {
        [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Spherical interpolation along the shorter arc.
pub fn slerp(a: [f32; 4], b: [f32; 4], f: f32) -> [f32; 4] {
    let mut b = b;
    let mut dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if dot < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        dot = -dot;
    }
    if dot > 0.9995 {
        return normalize4([
            a[0] + (b[0] - a[0]) * f,
            a[1] + (b[1] - a[1]) * f,
            a[2] + (b[2] - a[2]) * f,
            a[3] + (b[3] - a[3]) * f,
        ]);
    }
    let theta = dot.clamp(-1.0, 1.0).acos();
    let sin = theta.sin();
    let (wa, wb) = (((1.0 - f) * theta).sin() / sin, (f * theta).sin() / sin);
    normalize4([
        a[0] * wa + b[0] * wb,
        a[1] * wa + b[1] * wb,
        a[2] * wa + b[2] * wb,
        a[3] * wa + b[3] * wb,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Bone, Skin};

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn decompose_inverts_trs() {
        let q = normalize4([0.1, 0.7, -0.2, 0.6]);
        let m = trs([1.0, 2.0, 3.0], q, [2.0, 0.5, 1.5]);
        let (t, r, s) = decompose(&m);
        assert!(close(t, [1.0, 2.0, 3.0]));
        assert!(close(s, [2.0, 0.5, 1.5]), "{s:?}");
        let dot: f32 = r.iter().zip(&q).map(|(a, b)| a * b).sum();
        assert!(dot.abs() > 0.9999, "{r:?} vs {q:?}");
    }

    #[test]
    fn a_two_bone_arm_bends_its_skinned_tip() {
        // Upper arm at the origin, forearm one unit along x; a vertex at the
        // end of the forearm bound fully to it.
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let ident = [0.0, 0.0, 0.0, 1.0];
        let bones = vec![
            Bone {
                name: "upper".into(),
                parent: None,
                rest: model::IDENTITY,
                inherit: true,
                joint: true,
            },
            Bone {
                name: "fore".into(),
                parent: Some(0),
                rest: trs([1.0, 0.0, 0.0], ident, [1.0; 3]),
                inherit: true,
                joint: true,
            },
        ];
        let fore_bind_inverse = trs([-1.0, 0.0, 0.0], ident, [1.0; 3]);
        let mesh = Mesh {
            positions: vec![[2.0, 0.0, 0.0]],
            indices: vec![0, 0, 0],
            skin: Some(Skin {
                bones: vec![0, 1],
                inverse_bind: vec![model::IDENTITY, fore_bind_inverse],
                joints: vec![[1, 0, 0, 0]],
                weights: vec![[1.0, 0.0, 0.0, 0.0]],
                bind_positions: vec![[2.0, 0.0, 0.0]],
                bind_normals: vec![[0.0, 1.0, 0.0]],
                dual_quaternion: Vec::new(),
                skinned: true,
            }),
            ..Default::default()
        };
        // The clip turns the upper arm 90° about z at t = 1.
        let clip = Clip {
            name: "wave".into(),
            duration: 1.0,
            tracks: vec![Track {
                bone: 0,
                times: vec![0.0, 1.0],
                translation: vec![[0.0; 3]; 2],
                rotation: vec![ident, [0.0, 0.0, half, half]],
                scale: vec![[1.0; 3]; 2],
                matrices: Vec::new(),
            }],
            weights: Vec::new(),
        };
        let model = Model { bones, meshes: vec![mesh.clone()], ..Default::default() };
        let rest = skin_mesh(&mesh, &bone_worlds(&model, None, 0.0)).unwrap();
        assert!(close(rest.0[0], [2.0, 0.0, 0.0]), "{:?}", rest.0);
        let bent = skin_mesh(&mesh, &bone_worlds(&model, Some(&clip), 1.0)).unwrap();
        assert!(close(bent.0[0], [0.0, 2.0, 0.0]), "{:?}", bent.0);
        assert!(close(bent.1[0], [-1.0, 0.0, 0.0]), "{:?}", bent.1);
        // Halfway: 45°.
        let mid = skin_mesh(&mesh, &bone_worlds(&model, Some(&clip), 0.5)).unwrap();
        assert!(close(mid.0[0], [2.0 * half, 2.0 * half, 0.0]), "{:?}", mid.0);
    }

    /// ufbx's rule: between the two nearest shapes (an implicit zero shape
    /// at 0), extrapolated past the last two.
    #[test]
    fn in_between_shapes_blend_like_ufbx() {
        let close = |a: Vec<f32>, b: &[f32]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        assert!(close(in_between(&[1.0], 0.5), &[0.5]));
        assert!(close(in_between(&[1.0], 1.5), &[1.5]));
        assert!(close(in_between(&[0.5, 1.0], 0.25), &[0.5, 0.0]));
        assert!(close(in_between(&[0.5, 1.0], 0.75), &[0.5, 0.5]));
        assert!(close(in_between(&[0.5, 1.0], 1.5), &[-1.0, 2.0]));
        assert!(close(in_between(&[0.5, 1.0], 0.0), &[0.0, 0.0]));
        // A negative shape for negative weights.
        assert!(close(in_between(&[-1.0, 1.0], -0.5), &[0.5, 0.0]));
    }

    #[test]
    fn slerp_takes_the_short_way() {
        let a = [0.0, 0.0, 0.0, 1.0];
        let b = [0.0, 0.0, 0.0, -1.0]; // the same rotation
        let m = slerp(a, b, 0.5);
        assert!((m[3].abs() - 1.0).abs() < 1e-5);
    }
}
