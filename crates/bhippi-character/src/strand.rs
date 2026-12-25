//! Lashes, brows and beards as real, tapered strands; the hair of the head as
//! ribbons, each with a dozen strands on it that a picture cuts out.

use bhippi_formats::glb::GlbAsset;

use crate::math::*;

/// One strand or lock along its path.
pub(crate) struct Strand {
    pub path: Vec<V3>,
    /// The way its flat side faces, at the root.
    pub out: V3,
    /// Half its width at the root and at its widest.
    pub root: f32,
    pub wide: f32,
    /// Thickness by width.
    pub flat: f32,
    /// Where along it the narrowing to the tip begins, 0 to 1.
    pub taper: f32,
    /// Which stripe of the picture it wears.
    pub stripe: u32,
    pub stripes: u32,
}

impl Strand {
    /// Adds it to the mesh: three sides round, a point at the end.
    pub fn weave(&self, into: &mut GlbAsset) {
        let n = self.path.len();
        if n < 2 {
            return;
        }
        let first = into.positions.len() as u32;
        let mut out = self.out;
        let mut total = 0.0;
        let mut far = vec![0.0f32];
        for w in self.path.windows(2) {
            total += len(sub(w[1], w[0]));
            far.push(total);
        }
        let total = total.max(1e-6);
        for (i, p) in self.path.iter().enumerate() {
            let before = self.path[i.saturating_sub(1)];
            let after = self.path[(i + 1).min(n - 1)];
            let way = unit(sub(after, before));
            // Carried along without a twist.
            out = unit(sub(out, mul(way, dot(out, way))));
            let side = cross(way, out);
            let t = far[i] / total;
            let width = mix(self.root, self.wide, smooth(0.0, 0.25, t))
                * (1.0 - smooth(self.taper, 1.0, t)).max(0.04);
            let thick = width * self.flat;
            let ring = [
                (add(*p, sub(mul(side, -width), mul(out, thick * 0.5))), -0.4, 0.05),
                (add(*p, mul(out, thick)), 0.0, 0.5),
                (add(*p, sub(mul(side, width), mul(out, thick * 0.5))), 0.4, 0.95),
            ];
            for (at, lean, u) in ring {
                into.positions.push(at);
                into.normals.push(unit(add(mul(side, lean), out)));
                into.uvs.push([(self.stripe as f32 + u) / self.stripes as f32, t]);
            }
        }
        for i in 0..n as u32 - 1 {
            let (a, b) = (first + i * 3, first + i * 3 + 3);
            for (l, r) in [(0, 1), (1, 2), (2, 0)] {
                into.indices.extend([a + l, b + l, b + r, a + l, b + r, a + r]);
            }
        }
        let end = first + (n as u32 - 1) * 3;
        into.indices.extend([first, first + 1, first + 2, end, end + 2, end + 1]);
    }

    /// Adds it as an open ribbon, a little arched, for a picture that cuts
    /// the strands out.
    pub fn ribbon(&self, into: &mut GlbAsset) {
        let n = self.path.len();
        if n < 2 {
            return;
        }
        let first = into.positions.len() as u32;
        let mut far = vec![0.0f32];
        for w in self.path.windows(2) {
            far.push(far[far.len() - 1] + len(sub(w[1], w[0])));
        }
        let total = far[n - 1].max(1e-6);
        let mut out = self.out;
        for (i, p) in self.path.iter().enumerate() {
            let before = self.path[i.saturating_sub(1)];
            let after = self.path[(i + 1).min(n - 1)];
            let way = unit(sub(after, before));
            out = unit(sub(out, mul(way, dot(out, way))));
            let side = cross(way, out);
            let t = far[i] / total;
            let width = mix(self.root, self.wide, smooth(0.0, 0.3, t))
                * mix(1.0, 0.55, smooth(self.taper, 1.0, t));
            for (across, u) in [(-1.0f32, 0.02), (0.0, 0.5), (1.0, 0.98)] {
                let arch = mul(out, width * self.flat * (1.0 - across.abs()));
                into.positions.push(add(*p, add(mul(side, across * width), arch)));
                into.normals.push(unit(add(mul(side, across * 0.55), out)));
                into.uvs.push([(self.stripe as f32 + u) / self.stripes as f32, t]);
            }
        }
        for i in 0..n as u32 - 1 {
            let (a, b) = (first + i * 3, first + i * 3 + 3);
            for (l, r) in [(0, 1), (1, 2)] {
                into.indices.extend([a + l, b + l, b + r, a + l, b + r, a + r]);
            }
        }
    }
}
