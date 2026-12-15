//! Terrain (engine plan §13, task G3.25): a height texture, made by noise
//! nodes or read from an image, becomes a ground mesh. Foliage goes on it
//! with `scatter` (slope and height masks) and `instance` of `cross_quads`.

use std::sync::Arc;

use crate::nodes::geometry::plane;
use crate::registry::{NodeSpec, data, float, int};
use crate::value::{SocketType, Texture, Value};

pub(crate) fn register(v: &mut Vec<NodeSpec>) {
    v.push(NodeSpec {
        kind: "terrain",
        category: "geometry",
        doc: "A ground grid of `size` metres with `resolution` cells a side, raised by `height` metres times the height texture (read edge to edge, without wrapping, so image height maps fit exactly).",
        inputs: vec![
            data("height_map", SocketType::Texture, "Heights in 0–1 (noise or an image)"),
            float("size", 100.0, 0.01, 100_000.0, "Width and depth in metres"),
            int("resolution", 128, 1.0, 2048.0, "Cells along each side"),
            float("height", 10.0, -100_000.0, 100_000.0, "Metres at height 1"),
        ],
        outputs: vec![data("geometry", SocketType::Geometry, "The ground mesh")],
        eval: |i| {
            let n = i.i("resolution") as u32;
            let mut g = plane(i.f("size"), n);
            if let Some(t) = i.texture("height_map") {
                let hm = i.f("height");
                for (p, uv) in g.points.iter_mut().zip(&g.uvs) {
                    p[1] = sample_clamped(&t, uv[0], uv[1]) * hm;
                }
            }
            Ok(vec![Value::Geometry(Arc::new(g))])
        },
    });
}

/// Bilinear sample where u, v = 0 and 1 are the outer pixels' centres.
pub fn sample_clamped(t: &Texture, u: f32, v: f32) -> f32 {
    let (w, h) = (t.width as usize, t.height as usize);
    let x = (u.clamp(0.0, 1.0) * (w - 1) as f32).max(0.0);
    let y = (v.clamp(0.0, 1.0) * (h - 1) as f32).max(0.0);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let p = |x: usize, y: usize| t.pixels[y * w + x][0];
    let a = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * fx;
    let b = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * fx;
    a + (b - a) * fy
}
