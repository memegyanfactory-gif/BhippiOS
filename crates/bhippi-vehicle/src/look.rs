//! Pictures of a finished vehicle without a GPU: a small ray tracer with a
//! studio round it. For thumbnails in the library, and for checking a shape
//! while its settings are written.

use bhippi_formats::glb_scene::Scene;

use crate::math::*;
use crate::tree::Tree;

/// Where the camera stands: degrees round (0 the front, 90 the left side),
/// degrees up, its distance, what it looks at, and the lens' angle.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub yaw: f64,
    pub pitch: f64,
    pub dist: f64,
    pub aim: [f64; 3],
    pub fov: f64,
}

/// What is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Its materials.
    #[default]
    Full,
    /// Plain clay with the quads drawn on it.
    Wire,
    /// Stripes that show how smooth the surfaces are.
    Zebra,
}

struct Tri {
    n: [V; 3],
    uv: [[f32; 2]; 3],
    /// Where tiles of true size lie.
    tile: [[f32; 2]; 3],
    mat: u32,
    /// The edge between its last and first corner is a quad's fold.
    fold: u8,
}

/// A vehicle made ready for pictures.
pub struct Studio {
    tree: Tree,
    tris: Vec<Tri>,
    p: Vec<[V; 3]>,
    mats: Vec<Mat>,
    /// Colour pictures: width, height, three bytes a pixel.
    pics: Vec<(usize, usize, Vec<u8>)>,
    /// How much is there at each of a picture's points, for those with holes.
    holes: Vec<Vec<u8>>,
    /// Whether anything has holes: all else needs not be asked.
    holed: bool,
    size: V,
    mid: V,
    /// How far a ray goes, and how large the floor is, in car lengths.
    wide: f64,
}

struct Mat {
    color: V,
    metal: f64,
    rough: f64,
    coat: f64,
    f0: f64,
    alpha: f64,
    clear: bool,
    /// Where its picture is below this there is nothing; 0: it has no holes.
    cut: f64,
    glow: V,
    /// The picture of what it gives off, and how often it repeats.
    lit: Option<(usize, f64)>,
    /// Picture, and how often it repeats.
    pic: Option<(usize, f64)>,
    /// Relief: picture and how strong.
    bump: Option<(usize, f64)>,
    /// What is left of the lacquer, roughness, metal; and how often the
    /// picture repeats.
    worn: Option<(usize, f64)>,
    /// Its pictures are tiles of true size, and what weather left on them.
    tiled: bool,
    stain: Option<usize>,
}

fn rgb(c: [f32; 3]) -> V {
    v(f64::from(c[0]), f64::from(c[1]), f64::from(c[2]))
}

/// Where every node stands, its three ways and its place, with parts moved by
/// their names.
fn stood(scene: &Scene, pose: &[(String, f64)]) -> Vec<[V; 4]> {
    let way = |f: &[V; 4], q: V| f[0] * q.x + f[1] * q.y + f[2] * q.z;
    let asked = |n: &str| {
        let twin = |k: &String| n.strip_suffix(['l', 'r']) == Some(&format!("{k}_"));
        pose.iter().find(|(k, _)| k == n || twin(k)).map_or(0.0, |(_, by)| *by)
    };
    let value = |i: usize| match &scene.nodes[i].follow {
        Some(f) => {
            let (v, t) = (asked(&scene.nodes[f.node].name) as f32, f.table.clone());
            f64::from(bhippi_formats::Follow { node: i, lead: f.node, table: t }.at(v))
        }
        None => asked(&scene.nodes[i].name),
    };
    let (mut rest, mut frames) = (Vec::<V>::new(), Vec::<[V; 4]>::new());
    for node in &scene.nodes {
        // Parents come before what stands on them.
        let up = node.parent.and_then(|i| rest.get(i).copied()).unwrap_or_default();
        rest.push(up + rgb(node.translation));
    }
    // What points at another part does so once that stands where it should.
    for aimed in [false, true] {
        let before = std::mem::take(&mut frames);
        for (i, node) in scene.nodes.iter().enumerate() {
            let mut own = [X, Y, Z, rgb(node.translation)];
            if let Some(m) = &node.motion {
                let (axis, by) = (rgb(m.axis), value(i));
                match m.kind {
                    "slide" => own[3] += axis * by,
                    kind => {
                        let turns = if kind == "spin" { 360.0 } else { 1.0 };
                        for a in &mut own[..3] {
                            *a = turn(*a, axis, (by * turns).to_radians());
                        }
                    }
                }
            }
            let up = node.parent.map_or([X, Y, Z, V::default()], |i| frames[i]);
            if let Some(a) = node.aim.as_ref().filter(|_| aimed) {
                let to = way(&before[a.node], rgb(a.at)) + before[a.node][3];
                let to = to - (way(&up, own[3]) + up[3]);
                let (from, to) = (
                    (rest[a.node] + rgb(a.at) - rest[i]).unit(),
                    v(up[0].dot(to), up[1].dot(to), up[2].dot(to)).unit(),
                );
                let axis = from.cross(to);
                if axis.len() > 1e-9 {
                    let by = axis.len().atan2(from.dot(to));
                    for w in &mut own[..3] {
                        *w = turn(*w, axis.unit(), by);
                    }
                }
            }
            frames.push([
                way(&up, own[0]),
                way(&up, own[1]),
                way(&up, own[2]),
                way(&up, own[3]) + up[3],
            ]);
        }
    }
    frames
}

impl Studio {
    pub fn new(scene: &Scene) -> Studio {
        Studio::posed(scene, &[])
    }

    /// With its moving parts somewhere else: name and degrees, metres or
    /// turns.
    pub fn posed(scene: &Scene, pose: &[(String, f64)]) -> Studio {
        let (mut p, mut tris) = (Vec::new(), Vec::new());
        let way = |f: &[V; 4], q: V| f[0] * q.x + f[1] * q.y + f[2] * q.z;
        let frames = stood(scene, pose);
        for (node, own) in scene.nodes.iter().zip(&frames) {
            for mesh in &node.meshes {
                let pick = |l: &[[f32; 3]], i: u32| rgb(l[i as usize]);
                let mut before = [u32::MAX; 3];
                for t in mesh.indices.as_chunks::<3>().0 {
                    let c = [t[0], t[1], t[2]];
                    // A quad is written as (a, b, c) (a, c, d).
                    let second = c[0] == before[0] && c[1] == before[2];
                    tris.push(Tri {
                        n: c.map(|i| way(own, pick(&mesh.normals, i))),
                        uv: c.map(|i| mesh.uvs.get(i as usize).copied().unwrap_or_default()),
                        tile: c.map(|i| mesh.uvs2.get(i as usize).copied().unwrap_or_default()),
                        mat: mesh.material as u32,
                        fold: if second { 2 } else { 0 },
                    });
                    if second && let Some(k) = tris.len().checked_sub(2) {
                        tris[k].fold = 1;
                    }
                    p.push(c.map(|i| way(own, pick(&mesh.positions, i)) + own[3]));
                    before = if second { [u32::MAX; 3] } else { c };
                }
            }
        }
        let (mut lo, mut hi) = (V::of([1e9; 3]), V::of([-1e9; 3]));
        for q in p.iter().flatten() {
            lo = v(lo.x.min(q.x), lo.y.min(q.y), lo.z.min(q.z));
            hi = v(hi.x.max(q.x), hi.y.max(q.y), hi.z.max(q.z));
        }
        let (mut pics, mut holes) = (Vec::new(), Vec::new());
        let mut known: Vec<(usize, Option<usize>)> = Vec::new();
        let mut picture = |i: usize| -> Option<usize> {
            if let Some(k) = known.iter().find(|k| k.0 == i) {
                return k.1;
            }
            let made = image::load_from_memory(&scene.textures.get(i)?.bytes).ok().map(|p| {
                let cut = p.color().has_alpha();
                holes.push(if cut {
                    p.to_rgba8().pixels().map(|c| c[3]).collect()
                } else {
                    Vec::new()
                });
                let p = p.to_rgb8();
                pics.push((p.width() as usize, p.height() as usize, p.into_raw()));
                pics.len() - 1
            });
            known.push((i, made));
            made
        };
        let mats: Vec<Mat> = scene
            .materials
            .iter()
            .map(|m| Mat {
                color: rgb([m.base_color[0], m.base_color[1], m.base_color[2]]),
                metal: f64::from(m.metallic),
                rough: f64::from(m.roughness),
                coat: f64::from(m.clearcoat),
                f0: (f64::from(m.ior - 1.0) / f64::from(m.ior + 1.0)).powi(2),
                alpha: f64::from(m.base_color[3]),
                clear: m.blend,
                cut: f64::from(m.cutoff),
                glow: rgb(m.emissive) * f64::from(m.emissive_strength),
                pic: m
                    .base_color_texture
                    .and_then(&mut picture)
                    .map(|i| (i, f64::from(m.base_color_uv))),
                lit: m
                    .emissive_texture
                    .and_then(&mut picture)
                    .map(|i| (i, f64::from(m.base_color_uv))),
                worn: m
                    .metal_rough_texture
                    .and_then(&mut picture)
                    .map(|i| (i, f64::from(m.metal_rough_uv))),
                bump: m
                    .normal_texture
                    .and_then(&mut picture)
                    .map(|i| (i, f64::from(m.normal_scale))),
                tiled: m.tiled,
                stain: m.stain_texture.and_then(&mut picture),
            })
            .collect();
        let (size, mid) = (hi - lo, (lo + hi) * 0.5);
        let wide = (size.len() / 5.5).max(1.0);
        let holed = mats.iter().any(|m| m.cut > 0.0);
        Studio { tree: Tree::new(p.clone()), tris, p, mats, pics, holes, holed, size, mid, wide }
    }

    /// A view that shows all of it.
    pub fn whole(&self, yaw: f64, pitch: f64) -> View {
        let far = self.size.len() * 1.34;
        let aim = v(0.0, self.mid.y * 0.86, self.mid.z);
        let low = View { yaw, pitch, dist: far, aim: [aim.x, aim.y, aim.z], fov: 24.0 };
        if self.size.y < 0.62 * self.size.x.max(self.size.z) {
            return low;
        }
        // What is tall, a house or a tree, is fitted by its corners.
        let (sy, cy) = yaw.to_radians().sin_cos();
        let (sp, cp) = pitch.to_radians().sin_cos();
        let back = v(sy * cp, sp, cy * cp);
        let right = (-back).cross(Y).unit();
        let up = right.cross(-back);
        let k = (24f64.to_radians() / 2.0).tan() * 0.94;
        let mut dist: f64 = 0.1;
        for i in 0..8u8 {
            let half = |bit: u8, l: f64| if i & bit == 0 { -l / 2.0 } else { l / 2.0 };
            let c = v(half(1, self.size.x), half(2, self.size.y), half(4, self.size.z));
            let needs = (c.dot(up).abs() / k).max(c.dot(right).abs() / (k * 1.4));
            dist = dist.max(needs + c.dot(back));
        }
        View { yaw, pitch, dist, aim: [self.mid.x, self.mid.y, self.mid.z], fov: 24.0 }
    }

    /// Bytes, three a pixel, row by row.
    pub fn picture(&self, view: &View, w: usize, h: usize, style: Style) -> Vec<u8> {
        let (sy, cy) = view.yaw.to_radians().sin_cos();
        let (sp, cp) = view.pitch.to_radians().sin_cos();
        let aim = V::of(view.aim);
        let eye = aim + v(sy * cp, sp, cy * cp) * view.dist;
        let d = (aim - eye).unit();
        let right = d.cross(Y).unit();
        let up = right.cross(d);
        let k = (view.fov.to_radians() / 2.0).tan();
        let mut out = vec![0u8; w * h * 3];
        let threads = std::thread::available_parallelism().map_or(4, |t| t.get()).clamp(1, 10);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let rows: Vec<std::sync::Mutex<&mut [u8]>> =
            out.chunks_mut(w * 3).map(std::sync::Mutex::new).collect();
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    loop {
                        let y = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(row) = rows.get(y) else { return };
                        let Ok(mut row) = row.lock() else { return };
                        for x in 0..w {
                            let mut sum = V::default();
                            for (ox, oy) in
                                [(0.125, 0.375), (0.375, 0.875), (0.625, 0.125), (0.875, 0.625)]
                            {
                                let a = ((x as f64 + ox) / w as f64 * 2.0 - 1.0) * k * w as f64
                                    / h as f64;
                                let b = (1.0 - (y as f64 + oy) / h as f64 * 2.0) * k;
                                let ray = (d + right * a + up * b).unit();
                                let c =
                                    self.trace(eye, ray, style, 0, view.dist * k * 2.0 / h as f64);
                                // Each sample is tone mapped: bright spots do not eat edges.
                                sum += v(film(c.x), film(c.y), film(c.z));
                            }
                            let c = sum * 0.25;
                            for (j, q) in [c.x, c.y, c.z].iter().enumerate() {
                                row[x * 3 + j] = (q.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                            }
                        }
                    }
                });
            }
        });
        out
    }

    /// The material's colour here, with its picture.
    fn color(&self, t: &Tri, w: [f64; 3], m: &Mat) -> V {
        let Some((pic, times)) = m.pic else { return m.color };
        let px = self.pixel(pic, t, w, times, m.tiled);
        let line = |b: f64| b.powf(2.2);
        let c = v(m.color.x * line(px[0]), m.color.y * line(px[1]), m.color.z * line(px[2]));
        let Some(stain) = m.stain else { return c };
        let px = self.pixel(stain, t, w, 1.0, false).map(|b| line(b) / 0.8);
        v(c.x * px[0], c.y * px[1], c.z * px[2])
    }

    /// Whether there is something here: a leaf, not the gap beside it.
    fn there(&self, tri: u32, w: [f64; 3]) -> bool {
        let t = &self.tris[tri as usize];
        let m = &self.mats[t.mat as usize];
        let Some((pic, times)) = m.pic.filter(|_| m.cut > 0.0) else { return true };
        let holes = &self.holes[pic];
        let (wide, high, _) = &self.pics[pic];
        holes
            .get(self.point(t, w, times, m.tiled, *wide, *high))
            .is_none_or(|a| f64::from(*a) >= m.cut * 255.0)
    }

    /// What it gives off by itself: a screen shows its picture.
    fn glow(&self, t: &Tri, w: [f64; 3], m: &Mat) -> V {
        let Some((pic, times)) = m.lit else { return m.glow };
        let px = self.pixel(pic, t, w, times, false).map(|b| b.powf(2.2));
        v(m.glow.x * px[0], m.glow.y * px[1], m.glow.z * px[2])
    }

    fn pixel(&self, pic: usize, t: &Tri, w: [f64; 3], times: f64, tile: bool) -> [f64; 3] {
        let (wide, high, px) = &self.pics[pic];
        let i = self.point(t, w, times, tile, *wide, *high) * 3;
        [px[i], px[i + 1], px[i + 2]].map(|b| f64::from(b) / 255.0)
    }

    /// Which point of a picture this large lies here.
    fn point(
        &self,
        t: &Tri,
        w: [f64; 3],
        times: f64,
        tile: bool,
        wide: usize,
        high: usize,
    ) -> usize {
        let uv = if tile { &t.tile } else { &t.uv };
        let at = |k: usize| (0..3).map(|c| f64::from(uv[c][k]) * w[c]).sum::<f64>() * times;
        let place = |a: f64, n: usize| ((a.rem_euclid(1.0) * n as f64) as usize).min(n - 1);
        place(at(1), high) * wide + place(at(0), wide)
    }

    /// The normal with the material's relief on it.
    fn rough(&self, t: &Tri, c: [V; 3], w: [f64; 3], m: &Mat, n: V) -> V {
        let Some((pic, much)) = m.bump else { return n };
        let own = if m.tiled { &t.tile } else { &t.uv };
        let uv = |i: usize, k: usize| f64::from(own[i][k] - own[0][k]);
        let (e1, e2) = (c[1] - c[0], c[2] - c[0]);
        let (u1, v1, u2, v2) = (uv(1, 0), uv(1, 1), uv(2, 0), uv(2, 1));
        let area = u1 * v2 - u2 * v1;
        if area.abs() < 1e-14 {
            return n;
        }
        let along = (e1 * v2 - e2 * v1) * (1.0 / area);
        let along = (along - n * n.dot(along)).unit();
        let down = (e2 * u1 - e1 * u2) * (1.0 / area);
        let down = (down - n * n.dot(down)).unit();
        let b = self.pixel(pic, t, w, 1.0, m.tiled).map(|c| c * 2.0 - 1.0);
        // Rows of a picture run down, its green is up.
        (along * (b[0] * much) - down * (b[1] * much) + n * b[2]).unit()
    }

    fn trace(&self, o: V, d: V, style: Style, depth: usize, px: f64) -> V {
        let far = 60.0 * self.wide;
        let hit = if self.holed {
            self.tree.ray_by(o, d, far, &|k, w| self.there(k, w))
        } else {
            self.tree.ray(o, d, far)
        };
        let floor = if d.y < -1e-6 { -o.y / d.y } else { f64::MAX };
        let Some(hit) = hit.filter(|h| h.t < floor) else {
            if floor < 60.0 * self.wide {
                return self.floor(o + d * floor, d, style, depth);
            }
            return if style == Style::Zebra && depth > 0 { stripes(d) } else { backdrop(d) };
        };
        let t = &self.tris[hit.tri as usize];
        let c = self.p[hit.tri as usize];
        let p = o + d * hit.t;
        let mut n = (t.n[0] * hit.w[0] + t.n[1] * hit.w[1] + t.n[2] * hit.w[2]).unit();
        let face = (c[1] - c[0]).cross(c[2] - c[0]).unit();
        // Seen from behind: a fault in the mesh unless it is glass.
        let back = face.dot(d) > 0.0;
        let m = &self.mats[t.mat as usize];
        if back && !m.clear && style != Style::Full {
            return v(1.4, 0.0, 1.2);
        }
        if style == Style::Full {
            n = self.rough(t, c, hit.w, m, n);
        }
        if n.dot(d) > 0.0 {
            n = if back { n * -1.0 } else { (n - d * (n.dot(d) * 1.02)).unit() };
        }
        let r = (d - n * (2.0 * d.dot(n))).unit();
        let face = if back { face * -1.0 } else { face };
        let q = p + face * 0.0006;
        let see = (1.0 - (-d.dot(n)).clamp(0.0, 1.0)).powi(5);
        if style == Style::Zebra && depth == 0 {
            if m.clear {
                return stripes(r) * 0.8 + v(0.0, 0.02, 0.05);
            }
            return stripes(r) * 0.92 + v(0.02, 0.02, 0.02);
        }
        let color = self.color(t, hit.w, m);
        if style == Style::Wire && depth == 0 {
            let l = self.light(q, n) * 0.55;
            let mut c3 = v(0.62, 0.64, 0.68);
            if m.clear {
                c3 = v(0.30, 0.42, 0.50);
            } else if m.metal > 0.5 {
                c3 = v(0.60, 0.52, 0.40);
            } else if color.x + color.y + color.z < 0.25 {
                c3 = v(0.26, 0.27, 0.29);
            }
            // The distance to each edge that is not a fold.
            let mut near = f64::MAX;
            for e in 0..3 {
                let (a, b, w) = (c[(e + 1) % 3], c[(e + 2) % 3], hit.w[e]);
                let long = (b - a).len().max(1e-9);
                let area = (c[1] - c[0]).cross(c[2] - c[0]).len();
                let fold = match t.fold {
                    1 => e == 1,
                    2 => e == 2,
                    _ => false,
                };
                if !fold {
                    near = near.min(w * area / long);
                }
            }
            let line = smooth(0.35, 1.15, near / (px * hit.t / 7.0).max(1e-9));
            return v(c3.x * l.x, c3.y * l.y, c3.z * l.z) * (0.25 + 0.75 * line);
        }
        if m.clear {
            let f = m.f0 + (1.0 - m.f0) * see;
            let mirror =
                if depth < 2 { self.trace(q, r, style, depth + 1, px) } else { soft(r, 0.05) };
            let on = p - face * 0.0008;
            let through = if depth < 6 {
                self.trace(on, d, style, depth.max(2) + 1, px)
            } else {
                V::default()
            };
            let l = self.light(q, n);
            let body = v(color.x * l.x, color.y * l.y, color.z * l.z) * m.alpha;
            return mirror * f + (through * (1.0 - m.alpha) + body) * (1.0 - f);
        }
        let [coat, rough, metal] = m.worn.map_or([m.coat, m.rough, m.metal], |(i, times)| {
            let [c, r, b] = self.pixel(i, t, hit.w, times, m.tiled);
            [c * m.coat, r * m.rough, b * m.metal]
        });
        let l = self.light(q, n);
        let k = color * (1.0 - metal);
        let mut out = v(k.x * l.x, k.y * l.y, k.z * l.z) + self.glow(t, hit.w, m);
        // What the pigment, or the metal, mirrors.
        let shine = soft(r, rough);
        let open = l.y.clamp(0.0, 1.0).sqrt();
        let f = |c: f64| {
            let f0 = m.f0 * (1.0 - metal) + c * metal;
            f0 + (1.0 - f0) * see * (1.0 - rough)
        };
        out += v(shine.x * f(color.x), shine.y * f(color.y), shine.z * f(color.z)) * open;
        if coat > 0.0 {
            let f = (0.04 + 0.96 * see) * coat;
            let mirror =
                if depth < 2 { self.trace(q, r, style, depth + 2, px) } else { soft(r, 0.05) };
            out = out * (1.0 - f) + mirror * f;
        } else if rough < 0.12 && metal > 0.5 && depth < 5 {
            let mirror = self.trace(q, r, style, depth + 2, px);
            out = v(mirror.x * color.x, mirror.y * color.y, mirror.z * color.z);
        }
        out
    }

    /// Light falling on a place: the lamps overhead with their shadows and
    /// the light walls.
    fn light(&self, p: V, n: V) -> V {
        let mut sum = V::default();
        let turn = noise(p * 977.0, 0) * std::f64::consts::TAU;
        let (u, w) = {
            let u = if n.x.abs() < 0.9 { X.cross(n).unit() } else { Y.cross(n).unit() };
            (u, n.cross(u))
        };
        const RAYS: usize = 10;
        for i in 0..RAYS {
            let a = (i as f64 + 0.5) / RAYS as f64;
            let (r, b) = (a.sqrt(), i as f64 * 2.399_963 + turn);
            let d = u * (r * b.cos()) + w * (r * b.sin()) + n * (1.0 - a).sqrt();
            // Light comes in through glass and lenses.
            let solid = |k: u32, w: [f64; 3]| {
                !self.mats[self.tris[k as usize].mat as usize].clear && self.there(k, w)
            };
            if !self.tree.blocked_by(p, d, 3.0, &solid) {
                let c = soft(d, 0.6);
                sum += c * if d.y < 0.0 { 0.6 } else { 1.0 };
            }
        }
        sum * (1.0 / RAYS as f64)
    }

    fn floor(&self, p: V, d: V, style: Style, depth: usize) -> V {
        let far = (p.x * p.x + (p.z - self.mid.z).powi(2)).sqrt() / self.wide;
        let far = smooth(3.0, 16.0, far);
        let mut open = 1.0;
        if far < 0.98 {
            let turn = noise(p * 977.0, 0) * std::f64::consts::TAU;
            const RAYS: usize = 12;
            for i in 0..RAYS {
                let a = (i as f64 + 0.5) / RAYS as f64;
                let (r, b) = (a.sqrt() * 0.92, i as f64 * 2.399_963 + turn);
                let d = v(r * b.cos(), (1.0 - r * r).sqrt(), r * b.sin());
                if self.tree.blocked_by(p + Y * 0.001, d, 3.5 * self.wide, &|k, w| self.there(k, w))
                {
                    open -= 1.0 / RAYS as f64;
                }
            }
        }
        let c = v(0.20, 0.205, 0.215) * (open * 1.05);
        let see = 0.03 + 0.25 * (1.0 + d.y).clamp(0.0, 1.0).powi(5);
        let mut out = c.lerp(backdrop(v(d.x, 0.0, d.z).unit()), far);
        if depth == 0 && style == Style::Full && far < 0.9 {
            let m = self.trace(p + Y * 0.0005, v(d.x, -d.y, d.z), style, 2, 0.0);
            out = out * (1.0 - see) + m * see * (1.0 - far);
        }
        out
    }
}

fn film(x: f64) -> f64 {
    // A soft shoulder, then the screen's own curve.
    let x = x.max(0.0) * 1.25;
    let y = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    y.clamp(0.0, 1.0).powf(1.0 / 2.2)
}

fn backdrop(d: V) -> V {
    let t = smooth(-0.05, 0.6, d.y);
    v(0.30, 0.31, 0.33).lerp(v(0.09, 0.095, 0.11), t)
}

fn stripes(d: V) -> V {
    let a = d.y.asin().to_degrees();
    let s = (a / 9.0).rem_euclid(1.0);
    let k = smooth(0.0, 0.08, s) * (1.0 - smooth(0.5, 0.58, s));
    v(k, k, k)
}

/// The studio as something this rough mirrors it: a long soft light
/// overhead, a strip on each side, one behind.
fn soft(d: V, rough: f64) -> V {
    let mut c = if d.y < 0.0 {
        v(0.16, 0.165, 0.175).lerp(v(0.24, 0.245, 0.26), smooth(-0.25, 0.0, d.y))
    } else {
        v(0.22, 0.225, 0.24).lerp(v(0.055, 0.058, 0.066), smooth(0.0, 0.5, d.y))
    };
    let blur = 0.10 + rough * 3.2;
    let pane = |a: f64, b: f64, ha: f64, hb: f64| {
        let edge = |x: f64, h: f64| 1.0 - smooth(h - blur, h + blur, x.abs());
        edge(a, ha) * edge(b, hb) * (ha / (ha + blur * 0.55)) * (hb / (hb + blur * 0.55))
    };
    if d.y > 0.02 {
        let k = 4.2 / d.y;
        c += v(1.0, 0.985, 0.96) * (6.5 * pane(d.x * k, d.z * k, 1.25, 3.6));
        c += v(0.96, 0.98, 1.0)
            * (2.2
                * (pane(d.x * k - 4.6, d.z * k, 0.35, 4.4)
                    + pane(d.x * k + 4.6, d.z * k, 0.35, 4.4)));
    }
    if d.x.abs() > 0.05 {
        let k = 6.5 / d.x.abs();
        c += v(0.9, 0.95, 1.0) * (3.2 * pane(d.z * k, d.y * k - 2.2, 5.5, 0.6));
    }
    if d.z.abs() > 0.05 {
        let k = 7.5 / d.z.abs();
        c += v(1.0, 0.97, 0.92) * (3.0 * pane(d.x * k, d.y * k - 2.4, 2.8, 0.7));
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_formats::glb_scene::{SceneAim, SceneFollow, SceneMotion, SceneNode};

    /// A boom that lifts, its cylinder from the ground, and a jib that folds
    /// back as far as the boom goes up.
    #[test]
    fn cylinders_point_where_booms_have_gone() {
        let motion = |axis| {
            Some(SceneMotion { kind: "turn", axis, range: [0.0, 90.0], name: String::new() })
        };
        let scene = Scene {
            nodes: vec![
                SceneNode { name: "body".into(), ..SceneNode::default() },
                SceneNode {
                    name: "boom".into(),
                    parent: Some(0),
                    translation: [0.0, 1.0, 0.0],
                    motion: motion([-1.0, 0.0, 0.0]),
                    ..SceneNode::default()
                },
                SceneNode {
                    name: "barrel".into(),
                    parent: Some(0),
                    translation: [0.0, 1.0, -2.0],
                    aim: Some(SceneAim { node: 1, at: [0.0, 0.0, 2.0] }),
                    ..SceneNode::default()
                },
                SceneNode {
                    name: "jib".into(),
                    parent: Some(1),
                    translation: [0.0, 0.0, 3.0],
                    motion: motion([1.0, 0.0, 0.0]),
                    follow: Some(SceneFollow { node: 1, table: vec![[0.0, 0.0], [90.0, 90.0]] }),
                    ..SceneNode::default()
                },
            ],
            ..Scene::default()
        };
        let near = |a: V, b: V| assert!((a - b).len() < 1e-6, "{a:?} {b:?}");
        let still = stood(&scene, &[]);
        near(still[2][2], Z);
        let up = stood(&scene, &[("boom".into(), 90.0)]);
        // The end of the boom is right over its foot: 45 degrees up from the
        // barrel, two metres behind it.
        near(up[2][2], v(0.0, 1.0, 1.0).unit());
        near(up[2][3], v(0.0, 1.0, -2.0));
        near(up[3][3], v(0.0, 4.0, 0.0));
        near(up[3][2], Z);
    }
}
