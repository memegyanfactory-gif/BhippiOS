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

    /// Adds it as an open ribbon for a picture that cuts the strands out:
    /// arched, or plain where little of it is seen. `round` is told each
    /// place and its own normal and says which way the whole head of hair
    /// faces there: lit by that, ribbons read as one body and not as strips.
    pub fn card(&self, arched: bool, round: impl Fn(V3, V3) -> V3, into: &mut GlbAsset) {
        let across: &[(f32, f32)] = match arched {
            true => &[(-1.0, 0.01), (0.0, 0.5), (1.0, 0.99)],
            false => &[(-1.0, 0.01), (1.0, 0.99)],
        };
        self.sheet(across, round, into);
    }

    /// Adds it as one hair: a ribbon as thin as it, all solid.
    pub fn thread(&self, round: impl Fn(V3, V3) -> V3, into: &mut GlbAsset) {
        self.sheet(&[(-1.0, 0.4), (1.0, 0.6)], round, into);
    }

    fn sheet(&self, across: &[(f32, f32)], round: impl Fn(V3, V3) -> V3, into: &mut GlbAsset) {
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
                * mix(1.0, 0.45, smooth(self.taper, 1.0, t));
            for (x, u) in across {
                let arch = mul(out, width * self.flat * (1.0 - x.abs()));
                let at = add(*p, add(mul(side, x * width), arch));
                into.positions.push(at);
                into.normals.push(round(at, unit(add(mul(side, x * 0.55), out))));
                into.uvs.push([(self.stripe as f32 + u) / self.stripes as f32, t]);
            }
        }
        let wide = across.len() as u32;
        for i in 0..n as u32 - 1 {
            let (a, b) = (first + i * wide, first + (i + 1) * wide);
            for l in 0..wide - 1 {
                into.indices.extend([a + l, b + l, b + l + 1, a + l, b + l + 1, a + l + 1]);
            }
        }
    }
}

/// The path without the points it can do without: none left out lies
/// farther than `off` from it.
pub(crate) fn thinned(path: &[V3], off: f32) -> Vec<V3> {
    let mut out: Vec<V3> = path.first().copied().into_iter().collect();
    let mut from = 0;
    while from + 1 < path.len() {
        let near = |to: usize| {
            let line = sub(path[to], path[from]);
            let long = dot(line, line).max(1e-12);
            path[from + 1..to].iter().all(|p| {
                let d = sub(*p, path[from]);
                len(sub(d, mul(line, dot(d, line) / long))) < off
            })
        };
        let mut to = from + 1;
        while to + 1 < path.len() && to < from + 8 && near(to + 1) {
            to += 1;
        }
        out.push(path[to]);
        from = to;
    }
    out
}
