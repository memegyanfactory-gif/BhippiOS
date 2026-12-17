//! Column-major 4×4 matrices (`m[column][row]`, as `World::world_matrix`)
//! for wgpu's clip space (depth 0–1, right-handed, cameras look along −Z).

pub type M4 = [[f32; 4]; 4];
pub type V3 = [f32; 3];

pub const IDENTITY: M4 =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

pub fn mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

pub fn point(m: &M4, p: V3) -> V3 {
    let w = m[0][3] * p[0] + m[1][3] * p[1] + m[2][3] * p[2] + m[3][3];
    let w = if w.abs() < 1e-12 { 1.0 } else { w };
    [0, 1, 2].map(|r| (m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r]) / w)
}

pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn normalize(v: V3) -> V3 {
    let l = dot(v, v).sqrt();
    if l < 1e-9 { [0.0, 0.0, -1.0] } else { v.map(|c| c / l) }
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn scale(a: V3, s: f32) -> V3 {
    a.map(|c| c * s)
}

pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ]
}

pub fn ortho(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32) -> M4 {
    [
        [2.0 / (r - l), 0.0, 0.0, 0.0],
        [0.0, 2.0 / (t - b), 0.0, 0.0],
        [0.0, 0.0, -1.0 / (f - n), 0.0],
        [-(r + l) / (r - l), -(t + b) / (t - b), -n / (f - n), 1.0],
    ]
}

/// A view matrix at `eye` looking along `dir`.
pub fn look_to(eye: V3, dir: V3, up: V3) -> M4 {
    let f = normalize(dir);
    let up = if cross(f, up).iter().all(|c| c.abs() < 1e-5) { [1.0, 0.0, 0.0] } else { up };
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

/// The planes left, right, below and above what a matrix shows: the
/// normal points in, then the offset.
pub fn sides(m: &M4) -> [[f32; 4]; 4] {
    let row = |r: usize| [m[0][r], m[1][r], m[2][r], m[3][r]];
    [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)].map(|(r, sign)| {
        let (w, v) = (row(3), row(r));
        let p = [0, 1, 2, 3].map(|i| w[i] + sign * v[i]);
        let l = dot([p[0], p[1], p[2]], [p[0], p[1], p[2]]).sqrt().max(1e-12);
        p.map(|v| v / l)
    })
}

pub fn transpose(m: &M4) -> M4 {
    let mut o = [[0.0; 4]; 4];
    for (c, col) in m.iter().enumerate() {
        for (r, v) in col.iter().enumerate() {
            o[r][c] = *v;
        }
    }
    o
}

/// The inverse, or the identity when `m` cannot be inverted.
pub fn invert(m: &M4) -> M4 {
    // Row-major copy for the cofactor expansion.
    let a: [f32; 16] = std::array::from_fn(|i| m[i % 4][i / 4]);
    let mut inv = [0.0f32; 16];
    inv[0] = a[5] * a[10] * a[15] - a[5] * a[11] * a[14] - a[9] * a[6] * a[15]
        + a[9] * a[7] * a[14]
        + a[13] * a[6] * a[11]
        - a[13] * a[7] * a[10];
    inv[4] = -a[4] * a[10] * a[15] + a[4] * a[11] * a[14] + a[8] * a[6] * a[15]
        - a[8] * a[7] * a[14]
        - a[12] * a[6] * a[11]
        + a[12] * a[7] * a[10];
    inv[8] = a[4] * a[9] * a[15] - a[4] * a[11] * a[13] - a[8] * a[5] * a[15]
        + a[8] * a[7] * a[13]
        + a[12] * a[5] * a[11]
        - a[12] * a[7] * a[9];
    inv[12] = -a[4] * a[9] * a[14] + a[4] * a[10] * a[13] + a[8] * a[5] * a[14]
        - a[8] * a[6] * a[13]
        - a[12] * a[5] * a[10]
        + a[12] * a[6] * a[9];
    inv[1] = -a[1] * a[10] * a[15] + a[1] * a[11] * a[14] + a[9] * a[2] * a[15]
        - a[9] * a[3] * a[14]
        - a[13] * a[2] * a[11]
        + a[13] * a[3] * a[10];
    inv[5] = a[0] * a[10] * a[15] - a[0] * a[11] * a[14] - a[8] * a[2] * a[15]
        + a[8] * a[3] * a[14]
        + a[12] * a[2] * a[11]
        - a[12] * a[3] * a[10];
    inv[9] = -a[0] * a[9] * a[15] + a[0] * a[11] * a[13] + a[8] * a[1] * a[15]
        - a[8] * a[3] * a[13]
        - a[12] * a[1] * a[11]
        + a[12] * a[3] * a[9];
    inv[13] = a[0] * a[9] * a[14] - a[0] * a[10] * a[13] - a[8] * a[1] * a[14]
        + a[8] * a[2] * a[13]
        + a[12] * a[1] * a[10]
        - a[12] * a[2] * a[9];
    inv[2] = a[1] * a[6] * a[15] - a[1] * a[7] * a[14] - a[5] * a[2] * a[15]
        + a[5] * a[3] * a[14]
        + a[13] * a[2] * a[7]
        - a[13] * a[3] * a[6];
    inv[6] = -a[0] * a[6] * a[15] + a[0] * a[7] * a[14] + a[4] * a[2] * a[15]
        - a[4] * a[3] * a[14]
        - a[12] * a[2] * a[7]
        + a[12] * a[3] * a[6];
    inv[10] = a[0] * a[5] * a[15] - a[0] * a[7] * a[13] - a[4] * a[1] * a[15]
        + a[4] * a[3] * a[13]
        + a[12] * a[1] * a[7]
        - a[12] * a[3] * a[5];
    inv[14] = -a[0] * a[5] * a[14] + a[0] * a[6] * a[13] + a[4] * a[1] * a[14]
        - a[4] * a[2] * a[13]
        - a[12] * a[1] * a[6]
        + a[12] * a[2] * a[5];
    inv[3] = -a[1] * a[6] * a[11] + a[1] * a[7] * a[10] + a[5] * a[2] * a[11]
        - a[5] * a[3] * a[10]
        - a[9] * a[2] * a[7]
        + a[9] * a[3] * a[6];
    inv[7] = a[0] * a[6] * a[11] - a[0] * a[7] * a[10] - a[4] * a[2] * a[11]
        + a[4] * a[3] * a[10]
        + a[8] * a[2] * a[7]
        - a[8] * a[3] * a[6];
    inv[11] = -a[0] * a[5] * a[11] + a[0] * a[7] * a[9] + a[4] * a[1] * a[11]
        - a[4] * a[3] * a[9]
        - a[8] * a[1] * a[7]
        + a[8] * a[3] * a[5];
    inv[15] = a[0] * a[5] * a[10] - a[0] * a[6] * a[9] - a[4] * a[1] * a[10]
        + a[4] * a[2] * a[9]
        + a[8] * a[1] * a[6]
        - a[8] * a[2] * a[5];
    let det = a[0] * inv[0] + a[1] * inv[4] + a[2] * inv[8] + a[3] * inv[12];
    if det.abs() < 1e-20 {
        return IDENTITY;
    }
    // Back to column-major.
    std::array::from_fn(|c| std::array::from_fn(|r| inv[r * 4 + c] / det))
}

/// sRGB 0–1 to linear.
pub fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn linear4(c: [f32; 4]) -> [f32; 4] {
    [linear(c[0]), linear(c[1]), linear(c[2]), c[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_undoes_a_transform() {
        let m = mul(
            &look_to([1.0, 2.0, 3.0], [0.3, -0.2, -1.0], [0.0, 1.0, 0.0]),
            &perspective(1.0, 1.5, 0.1, 100.0),
        );
        let back = mul(&m, &invert(&m));
        for (c, col) in back.iter().enumerate() {
            for (r, v) in col.iter().enumerate() {
                assert!((v - if c == r { 1.0 } else { 0.0 }).abs() < 1e-4, "{back:?}");
            }
        }
    }

    #[test]
    fn cameras_look_along_minus_z_into_0_to_1_depth() {
        let vp = mul(
            &perspective(1.0, 1.0, 1.0, 10.0),
            &look_to([0.0; 3], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        );
        let near = point(&vp, [0.0, 0.0, -1.0]);
        let far = point(&vp, [0.0, 0.0, -10.0]);
        assert!(near[2].abs() < 1e-5 && (far[2] - 1.0).abs() < 1e-5);
        let o = ortho(-1.0, 1.0, -1.0, 1.0, 0.0, 10.0);
        assert_eq!(point(&o, [1.0, -1.0, -10.0]), [1.0, -1.0, 1.0]);
    }
}
