//! The unwrap: every island a rectangle, packed into one square.

use crate::mesh::Geo;

/// Where an island lies in the square.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place {
    /// Its lower corner in metres, before it is moved.
    lo: [f64; 2],
    at: [f64; 2],
    /// Squares to a metre. The longest islands have less than the others.
    pub scale: f64,
    turned: bool,
    pub used: bool,
}

impl Place {
    pub fn uv(&self, a: [f64; 2]) -> [f64; 2] {
        let q = [(a[0] - self.lo[0]) * self.scale, (a[1] - self.lo[1]) * self.scale];
        let q = if self.turned { [q[1], q[0]] } else { q };
        [self.at[0] + q[0], self.at[1] + q[1]]
    }
}

/// Packs the islands of several meshes; `share` says how finely each is drawn:
/// 1 as all, 0.5 half as fine, 0 not at all.
/// Returns a place for each island of each mesh, and how many metres one
/// side of the square is.
pub(crate) fn pack(meshes: &[&Geo], share: &dyn Fn(usize, u32) -> f64) -> (Vec<Vec<Place>>, f64) {
    struct Island {
        mesh: usize,
        isl: usize,
        lo: [f64; 2],
        size: [f64; 2],
        turned: bool,
        share: f64,
    }
    let mut all: Vec<Island> = Vec::new();
    let mut places: Vec<Vec<Place>> = Vec::new();
    for (k, g) in meshes.iter().enumerate() {
        let n = g.islands() as usize;
        let mut box_of = vec![([f64::MAX; 2], [f64::MIN; 2]); n];
        for (uv, i) in g.uv.iter().zip(&g.isl) {
            let b = &mut box_of[*i as usize];
            for d in 0..2 {
                b.0[d] = b.0[d].min(uv[d]);
                b.1[d] = b.1[d].max(uv[d]);
            }
        }
        places.push(vec![Place::default(); n]);
        for (i, (lo, hi)) in box_of.iter().enumerate() {
            let share = if lo[0] > hi[0] { 0.0 } else { share(k, i as u32) };
            if share <= 0.0 {
                continue;
            }
            let size = [(hi[0] - lo[0]) * share, (hi[1] - lo[1]) * share];
            let turned = size[1] > size[0];
            let size = if turned { [size[1], size[0]] } else { size };
            all.push(Island { mesh: k, isl: i, lo: *lo, size, turned, share });
        }
    }
    all.sort_by(|a, b| b.size[1].total_cmp(&a.size[1]).then(b.size[0].total_cmp(&a.size[0])));
    // A thing as large as a ship gets a larger picture, and pixels are dear.
    let area: f64 = all.iter().map(|a| a.size[0] * a.size[1]).sum();
    let gutter = if area > 1200.0 { 1.5 } else { 2.6 } / 1024.0;
    // Rows from the highest islands to the lowest; small ones fill the ends.
    let lay = |scale: f64, out: Option<&mut Vec<Vec<Place>>>| -> bool {
        let mut shelves: Vec<(f64, f64, f64)> = Vec::new();
        let mut top = gutter;
        let mut found: Vec<([f64; 2], f64)> = Vec::with_capacity(all.len());
        let mut open = 0;
        for a in &all {
            let s = scale.min((1.0 - 2.0 * gutter) / a.size[0].max(1e-9));
            let (w, h) = (a.size[0] * s + gutter, a.size[1] * s + gutter);
            let fit = shelves[open..].iter().position(|q| q.2 + w <= 1.0 && h <= q.1);
            let k = match fit {
                Some(k) => k + open,
                None => {
                    if top + h > 1.0 {
                        return false;
                    }
                    shelves.push((top, h, gutter));
                    top += h;
                    shelves.len() - 1
                }
            };
            found.push(([shelves[k].2, shelves[k].0], s));
            shelves[k].2 += w;
            while open < shelves.len() && shelves[open].2 > 0.997 {
                open += 1;
            }
        }
        if let Some(out) = out {
            for (a, (at, s)) in all.iter().zip(found) {
                out[a.mesh][a.isl] =
                    Place { lo: a.lo, at, scale: s * a.share, turned: a.turned, used: true };
            }
        }
        true
    };
    // From a square of ten kilometres to one of half a metre.
    let (mut lo, mut hi) = (1e-4f64, 2.0f64);
    for _ in 0..24 {
        let mid = (lo * hi).sqrt();
        if lay(mid, None) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lay(lo, Some(&mut places));
    (places, 1.0 / lo)
}
