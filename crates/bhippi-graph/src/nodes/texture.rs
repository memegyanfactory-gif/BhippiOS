//! Texture nodes (engine plan §10.1a N2, task G3.33): image, noise,
//! voronoi, gradient, blend, levels, mask, invert, colour ramp and
//! normal-from-height. Textures tile: every procedural one wraps around.

use std::path::Path;
use std::sync::Arc;

use crate::registry::{NodeSpec, boolean, choice, color, data, float, int, seed, size, text};
use crate::rng::{fbm, voronoi};
use crate::value::{SocketType, Texture, Value};

const T: SocketType = SocketType::Texture;

fn tex_out() -> Vec<crate::registry::SocketSpec> {
    vec![data("texture", T, "The result")]
}

fn out(t: Texture) -> Result<Vec<Value>, String> {
    Ok(vec![Value::Texture(Arc::new(t))])
}

fn grey(v: f32) -> [f32; 4] {
    [v, v, v, 1.0]
}

/// The blend modes of `blend` and of layers.
pub const BLEND_MODES: &[&str] =
    &["mix", "multiply", "add", "subtract", "screen", "overlay", "max", "min"];

/// One channel blended: `a` below, `b` on top.
pub fn blend_value(mode: &str, a: f32, b: f32) -> f32 {
    match mode {
        "multiply" => a * b,
        "add" => a + b,
        "subtract" => a - b,
        "screen" => 1.0 - (1.0 - a) * (1.0 - b),
        "overlay" => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        "max" => a.max(b),
        "min" => a.min(b),
        _ => b,
    }
}

/// The size a texture made from inputs gets: the largest of them.
fn size_of(ts: &[&Option<Arc<Texture>>]) -> (u32, u32) {
    ts.iter().filter_map(|t| t.as_ref()).fold((1, 1), |(w, h), t| (w.max(t.width), h.max(t.height)))
}

pub(crate) fn register(v: &mut Vec<NodeSpec>) {
    v.push(NodeSpec {
        kind: "noise",
        category: "texture",
        doc: "Fractal gradient noise in 0–1 (grey). Tiles seamlessly.",
        inputs: vec![
            size(),
            float("scale", 4.0, 1.0, 1024.0, "Features across the texture (whole number)"),
            int("octaves", 4, 1.0, 12.0, "Layers of finer detail"),
            float("roughness", 0.5, 0.0, 1.0, "How strong each finer layer is"),
            seed(),
        ],
        outputs: tex_out(),
        eval: |i| {
            let s = i.i("size") as u32;
            let (sc, oc, ro, sd) =
                (i.f("scale"), i.i("octaves") as u32, i.f("roughness"), i.seed());
            out(Texture::from_fn(s, s, |u, v| grey(fbm(u, v, sc, oc, ro, sd))))
        },
    });
    v.push(NodeSpec {
        kind: "voronoi",
        category: "texture",
        doc: "Distance to the nearest random cell point (0 at the point, about 1 between): stones, cells, cracks.",
        inputs: vec![
            size(),
            float("scale", 8.0, 1.0, 1024.0, "Cells across the texture"),
            seed(),
        ],
        outputs: tex_out(),
        eval: |i| {
            let s = i.i("size") as u32;
            let (sc, sd) = (i.f("scale"), i.seed());
            out(Texture::from_fn(s, s, |u, v| grey(voronoi(u, v, sc, sd))))
        },
    });
    v.push(NodeSpec {
        kind: "gradient",
        category: "texture",
        doc: "A ramp from 0 to 1: along U, along V, from the centre out, or a band across V (1 in the middle: paths, rivers).",
        inputs: vec![
            size(),
            choice("shape", &["u", "v", "radial", "band"], "Which ramp"),
            float("width", 0.2, 0.0, 1.0, "Band width (band only)"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let s = i.i("size") as u32;
            let shape = i.text("shape").to_string();
            let w = i.f("width").max(1e-6);
            out(Texture::from_fn(s, s, move |u, v| {
                grey(match shape.as_str() {
                    "v" => v,
                    "radial" => ((u - 0.5).hypot(v - 0.5) * 2.0).min(1.0),
                    "band" => (1.0 - ((v - 0.5).abs() / (w / 2.0))).clamp(0.0, 1.0),
                    _ => u,
                })
            }))
        },
    });
    v.push(NodeSpec {
        kind: "image",
        category: "texture",
        doc: "A PNG or JPEG file (path relative to the game project, or to the graph's folder outside one). 16-bit greys keep their precision for height maps.",
        inputs: vec![
            text("path", "", "Image file"),
            boolean("srgb", false, "A colour picture: turn its sRGB colours into linear ones (leave off for heights and masks)"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let p = Path::new(i.text("path"));
            let full = match (&i.base_dir, p.is_relative()) {
                (Some(d), true) => d.join(p),
                _ => p.to_path_buf(),
            };
            let mut t = load_image(&full)?;
            if i.b("srgb") {
                for p in &mut t.pixels {
                    for x in &mut p[..3] {
                        *x = if *x <= 0.04045 { *x / 12.92 } else { ((*x + 0.055) / 1.055).powf(2.4) };
                    }
                }
            }
            out(t)
        },
    });
    v.push(NodeSpec {
        kind: "blend",
        category: "texture",
        doc: "Blends `b` over `a` by `factor` (a number or a mask texture) with a blend mode.",
        inputs: vec![
            data("a", T, "Below"),
            data("b", T, "On top"),
            data("factor", T, "How much of `b` (white: all)"),
            choice("mode", BLEND_MODES, "How they combine"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let (a, b, f) = (i.texture("a"), i.texture("b"), i.texture("factor"));
            let (w, h) = size_of(&[&a, &b, &f]);
            let mode = i.text("mode").to_string();
            let a = a.unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            let b = b.unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            let f = f.unwrap_or_else(|| Arc::new(Texture::flat(grey(1.0))));
            out(Texture::from_fn(w, h, |u, v| {
                let (x, y, k) = (a.sample(u, v), b.sample(u, v), f.value(u, v).clamp(0.0, 1.0));
                [0, 1, 2, 3].map(|c| x[c] + (blend_value(&mode, x[c], y[c]) - x[c]) * k)
            }))
        },
    });
    v.push(NodeSpec {
        kind: "levels",
        category: "texture",
        doc: "Maps `in_min`–`in_max` onto `out_min`–`out_max` (clamped), with a gamma in between.",
        inputs: vec![
            data("texture", T, "Input"),
            float("in_min", 0.0, -100_000.0, 100_000.0, "Input black"),
            float("in_max", 1.0, -100_000.0, 100_000.0, "Input white"),
            float("gamma", 1.0, 0.01, 100.0, "Midtone curve"),
            float("out_min", 0.0, -100_000.0, 100_000.0, "Output black"),
            float("out_max", 1.0, -100_000.0, 100_000.0, "Output white"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let t = i.texture("texture").unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            let (a, b, g, c, d) =
                (i.f("in_min"), i.f("in_max"), i.f("gamma"), i.f("out_min"), i.f("out_max"));
            let span = if (b - a).abs() < 1e-9 { 1e-9 } else { b - a };
            let mut o = (*t).clone();
            for p in &mut o.pixels {
                for x in &mut p[..3] {
                    let n = ((*x - a) / span).clamp(0.0, 1.0).powf(1.0 / g);
                    *x = c + (d - c) * n;
                }
            }
            out(o)
        },
    });
    v.push(NodeSpec {
        kind: "mask",
        category: "texture",
        doc: "A soft threshold: 0 below `low`, 1 above `high`, smooth in between.",
        inputs: vec![
            data("texture", T, "Input (first channel)"),
            float("low", 0.4, -100_000.0, 100_000.0, "Where the mask starts"),
            float("high", 0.6, -100_000.0, 100_000.0, "Where it is full"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let t = i.texture("texture").unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            let (lo, hi) = (i.f("low"), i.f("high"));
            let mut o = (*t).clone();
            for p in &mut o.pixels {
                *p = grey(smoothstep(lo, hi, p[0]));
            }
            out(o)
        },
    });
    v.push(NodeSpec {
        kind: "invert",
        category: "texture",
        doc: "1 − value on the colour channels.",
        inputs: vec![data("texture", T, "Input")],
        outputs: tex_out(),
        eval: |i| {
            let t = i.texture("texture").unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            let mut o = (*t).clone();
            for p in &mut o.pixels {
                for x in &mut p[..3] {
                    *x = 1.0 - *x;
                }
            }
            out(o)
        },
    });
    v.push(NodeSpec {
        kind: "color_ramp",
        category: "texture",
        doc: "Colours a grey texture: 0 becomes `low`, 1 becomes `high`.",
        inputs: vec![
            data("texture", T, "Grey input"),
            color("low", [0.0, 0.0, 0.0, 1.0], "Colour at 0"),
            color("high", [1.0, 1.0, 1.0, 1.0], "Colour at 1"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let t = i.texture("texture").unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            let (a, b) = (i.color("low"), i.color("high"));
            let mut o = (*t).clone();
            for p in &mut o.pixels {
                let k = p[0].clamp(0.0, 1.0);
                *p = [0, 1, 2, 3].map(|c| a[c] + (b[c] - a[c]) * k);
            }
            out(o)
        },
    });
    v.push(NodeSpec {
        kind: "normal_from_height",
        category: "texture",
        doc: "A tangent-space normal map (RGB in 0–1) from a height texture.",
        inputs: vec![
            data("height", T, "Height (first channel)"),
            float("strength", 1.0, 0.0, 1000.0, "Steepness"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let h = i.texture("height").unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            out(normal_from_height(&h, i.f("strength")))
        },
    });
    v.push(NodeSpec {
        kind: "slope",
        category: "texture",
        doc: "Slope of a height texture as a grey mask: 0 flat, 1 at `max_degrees` or steeper. `height_scale` is metres per unit of height over the texture's width in metres (`extent`).",
        inputs: vec![
            data("height", T, "Height (first channel)"),
            float("height_scale", 1.0, 0.0, 100_000.0, "Metres per unit of height"),
            float("extent", 1.0, 0.001, 100_000.0, "Width the texture covers, metres"),
            float("max_degrees", 45.0, 0.1, 90.0, "Slope that gives 1"),
            boolean("wrap", true, "The texture tiles; off for height-map images, whose edges do not meet"),
        ],
        outputs: tex_out(),
        eval: |i| {
            let h = i.texture("height").unwrap_or_else(|| Arc::new(Texture::flat(grey(0.0))));
            let (hs, ex, md) = (i.f("height_scale"), i.f("extent"), i.f("max_degrees"));
            let (w, ht) = (h.width as i64, h.height as i64);
            let wrap = i.b("wrap");
            let at = |x: i64, y: i64| {
                let (x, y) = if wrap {
                    (x.rem_euclid(w), y.rem_euclid(ht))
                } else {
                    (x.clamp(0, w - 1), y.clamp(0, ht - 1))
                };
                h.pixels[(y * w + x) as usize][0]
            };
            let dx = ex / w as f32;
            let mut o = Texture { width: h.width, height: h.height, pixels: Vec::new() };
            for y in 0..ht {
                for x in 0..w {
                    let gx = (at(x + 1, y) - at(x - 1, y)) * hs / (2.0 * dx);
                    let gy = (at(x, y + 1) - at(x, y - 1)) * hs / (2.0 * dx);
                    let deg = gx.hypot(gy).atan().to_degrees();
                    o.pixels.push(grey((deg / md).min(1.0)));
                }
            }
            out(o)
        },
    });
}

pub fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    if hi <= lo {
        return if x >= hi { 1.0 } else { 0.0 };
    }
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn normal_from_height(h: &Texture, strength: f32) -> Texture {
    let (w, ht) = (h.width as i64, h.height as i64);
    let at = |x: i64, y: i64| h.pixels[(y.rem_euclid(ht) * w + x.rem_euclid(w)) as usize][0];
    let mut o =
        Texture { width: h.width, height: h.height, pixels: Vec::with_capacity(h.pixels.len()) };
    for y in 0..ht {
        for x in 0..w {
            let dx = (at(x + 1, y) - at(x - 1, y)) * strength * w as f32 / 2.0 / 64.0;
            let dy = (at(x, y + 1) - at(x, y - 1)) * strength * ht as f32 / 2.0 / 64.0;
            let n = crate::value::normalize([-dx, -dy, 1.0]);
            o.pixels.push([n[0] * 0.5 + 0.5, n[1] * 0.5 + 0.5, n[2] * 0.5 + 0.5, 1.0]);
        }
    }
    o
}

/// Reads a PNG or JPEG as a linear texture (no colour-space change: heights
/// stay what the file says).
pub fn load_image(path: &Path) -> Result<Texture, String> {
    let img =
        image::open(path).map_err(|e| format!("cannot read image `{}`: {e}", path.display()))?;
    if img.width() > 8192 || img.height() > 8192 {
        return Err(format!("image `{}` is larger than 8192 pixels", path.display()));
    }
    let rgba = img.to_rgba32f();
    Ok(Texture {
        width: rgba.width(),
        height: rgba.height(),
        pixels: rgba.pixels().map(|p| p.0).collect(),
    })
}
