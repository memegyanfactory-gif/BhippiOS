//! Distance versions of a model (engine plan G3.54b): what is drawn in its
//! place from farther off, where nobody can tell. The nearest one still has
//! all its materials and what shows through its panes, but not more faces and
//! larger pictures than the eye gets; in the next the panes are dark and what
//! is behind them is gone; the farthest has no pictures at all: every face has
//! one colour, and a plant is a picture of itself on two boards.
//!
//! They are plain `.glb` files beside the model: `oak.glb`, `oak.far1.glb`,
//! `oak.far2.glb`, `oak.far3.glb`. The engine picks by how large the model is
//! on the screen. Wheels stay nodes of their own in the first two, so that
//! they can turn.

use std::collections::{HashMap, HashSet};

use crate::glb_scene::{
    Scene, SceneLamp, SceneLight, SceneMaterial, SceneMesh, SceneNode, ScenePlant, SceneTexture,
    write_scene,
};
use crate::{LampFunction, Material, Model, Surface, Texture};

type V3 = [f32; 3];

/// How many versions there are beside the model itself.
pub const STEPS: usize = 3;

/// Each is for a model whose radius on the screen is no more pixels than
/// this. A face may be off by about one pixel then.
pub const UNTIL: [f32; STEPS] = [700.0, 150.0, 34.0];

/// So many triangles each has at most, and so many pixels a side the pictures
/// of those that have some.
const TRIANGLES: [usize; STEPS] = [60_000, 14_000, 1_600];
const PIXELS: [u32; STEPS - 1] = [1024, 256];
/// More lamps and windows than this are not drawn one by one in the last
/// version.
const SQUARES: usize = 420;
/// The side of the picture a plant is far away.
const BOARD: usize = 256;

/// The file of a model's version `step` (from 1), beside the model.
pub fn beside(file: &str, step: usize) -> String {
    let (stem, end) = file.rsplit_once('.').unwrap_or((file, "glb"));
    format!("{stem}.far{step}.{end}")
}

/// Whether a file is one of these versions.
pub fn is_far(file: &std::path::Path) -> bool {
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    (1..=STEPS).any(|step| stem.ends_with(&format!(".far{step}")))
}

/// Makes them all, as `.glb` files. The model's textures are decoded.
pub fn versions(model: &mut Model) -> Result<Vec<Vec<u8>>, String> {
    let mut soup = Soup::of(model);
    windows(model, &mut soup);
    if soup.faces.is_empty() {
        return Err("there is nothing to see of it".into());
    }
    // Each is made from the one before, which is off by a fraction of what
    // this one may be.
    let mut made = Vec::new();
    for step in 0..STEPS {
        soup.lift(model, step);
        let (mut scene, mut rest) = soup.version(model, step);
        if step == 0 {
            if scene.nodes.iter().any(|n| n.name == "body") {
                // Where its lamps throw their light from: a game reads it
                // here.
                scene.lights = model.lights.iter().map(light).collect();
            }
            // From here on nobody looks through a pane any more.
            let shine = rest.lenses(model);
            rest.lamps_out(model, &shine);
        }
        made.push(write_scene(&scene)?);
        soup = rest;
    }
    Ok(made)
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f32) -> V3 {
    a.map(|v| v * k)
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    let far = dot(a, a).sqrt();
    if far > 1e-20 { scale(a, 1.0 / far) } else { [0.0, 1.0, 0.0] }
}
fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0).round() as u8
}

/// A corner of a face: a place and what lies there.
#[derive(Clone, Copy)]
struct Corner {
    point: u32,
    normal: V3,
    uv: [f32; 2],
    uv2: [f32; 2],
}

/// What can be seen of a model from outside.
#[derive(Default)]
struct Soup {
    points: Vec<V3>,
    corners: Vec<Corner>,
    faces: Vec<[u32; 3]>,
    /// The material of each face; one more than there are for none.
    of: Vec<usize>,
    /// The wheel it is a part of; 0 none, else one more than its number.
    on: Vec<usize>,
    /// The wheels' names and hubs.
    wheels: Vec<(String, V3)>,
    /// Whether it shows from outside: through the panes, and past them.
    shows: Vec<[bool; 2]>,
    /// The box around it all.
    lo: V3,
    hi: V3,
}

/// Its picture cuts it out: leaves, nets.
fn cuts(m: Option<&Material>) -> bool {
    m.is_some_and(|m| m.cutoff > 0.0 && m.base_color_texture.is_some())
}

fn see_through(m: &Material) -> bool {
    m.transmission > 0.0 || m.base_color[3] < 0.98
}

/// The lens of a lamp: clear, or red or amber. A window or a canopy is dark
/// from farther off, for it is dark behind it.
fn is_lens(m: &Material) -> bool {
    let [r, g, b, _] = m.base_color;
    let (least, most) = (r.min(g).min(b), r.max(g).max(b));
    see_through(m) && (least > 0.65 || (least < 0.09 && most > 0.4))
}

impl Soup {
    fn of(model: &Model) -> Self {
        let mut s = Self {
            points: Vec::new(),
            corners: Vec::new(),
            faces: Vec::new(),
            of: Vec::new(),
            on: Vec::new(),
            wheels: Vec::new(),
            shows: Vec::new(),
            lo: [f32::MAX; 3],
            hi: [f32::MIN; 3],
        };
        let wheel_of = wheels(model, &mut s.wheels);
        for mesh in &model.meshes {
            for p in &mesh.positions {
                for k in 0..3 {
                    s.lo[k] = s.lo[k].min(p[k]);
                    s.hi[k] = s.hi[k].max(p[k]);
                }
            }
        }
        // Points nearer than this are one.
        let near = (s.size() * 2e-5).max(1e-5);
        let mut known: HashMap<[i64; 3], u32> = HashMap::new();
        for mesh in &model.meshes {
            let material = mesh.material.unwrap_or(model.materials.len());
            let at = |i: usize| mesh.uvs.get(i).copied().unwrap_or_default();
            let first = s.corners.len() as u32;
            let on = mesh.node.and_then(|n| *wheel_of.get(n)?).map_or(0, |w| w + 1);
            for (i, p) in mesh.positions.iter().enumerate() {
                let key = p.map(|v| (v / near).round() as i64);
                let point = *known.entry(key).or_insert_with(|| {
                    s.points.push(*p);
                    s.points.len() as u32 - 1
                });
                s.corners.push(Corner {
                    point,
                    normal: mesh.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                    uv: at(i),
                    uv2: mesh.uvs2.get(i).copied().unwrap_or_else(|| at(i)),
                });
            }
            for t in mesh.indices.as_chunks::<3>().0 {
                let face = t.map(|i| first + i);
                let [a, b, c] = face.map(|c| s.corners[c as usize].point);
                if a != b && b != c && a != c {
                    s.faces.push(face);
                    s.of.push(material);
                    s.on.push(on);
                }
            }
        }
        s.shows = s.seen(model);
        s
    }

    fn size(&self) -> f32 {
        let d = sub(self.hi, self.lo);
        dot(d, d).sqrt().max(1e-6)
    }

    fn place(&self, corner: u32) -> V3 {
        self.points[self.corners[corner as usize].point as usize]
    }

    fn corners_of(&self, face: usize) -> [V3; 3] {
        self.faces[face].map(|c| self.place(c))
    }

    /// Which faces show from somewhere outside: with panes one can look
    /// through, and with solid ones.
    fn seen(&self, model: &Model) -> Vec<[bool; 2]> {
        const VIEWS: usize = 48;
        const SIDE: usize = 1024;
        let middle = scale(add(self.lo, self.hi), 0.5);
        let radius = self.size() * 0.5;
        let two_sided: Vec<bool> = self.of.iter().map(|m| cuts(model.materials.get(*m))).collect();
        let pane: Vec<bool> =
            self.of.iter().map(|m| model.materials.get(*m).is_some_and(see_through)).collect();
        let lamp: Vec<bool> =
            self.of.iter().map(|m| Shines::of(model.materials.get(*m)).is_some()).collect();
        let from_below = if lamp.contains(&true) { 8 } else { 0 };
        let views: Vec<V3> = (0..VIEWS + from_below)
            .map(|i| {
                // All around, and from below only at a slant; but one looks
                // up at a lamp from right below it.
                let y = if i < VIEWS {
                    1.0 - (i as f32 + 0.5) / VIEWS as f32 * 1.4
                } else {
                    -0.55 - (i - VIEWS) as f32 * 0.06
                };
                let turn = i as f32 * 2.399_963;
                let r = (1.0 - y * y).max(0.0).sqrt();
                [r * turn.cos(), y, r * turn.sin()]
            })
            .collect();
        let from = |d: V3| -> Vec<(u32, [bool; 2])> {
            let right = unit(cross([0.0, 1.0, 0.0], d));
            let right = if d[1].abs() > 0.999 { [1.0, 0.0, 0.0] } else { right };
            let up = cross(d, right);
            let per = SIDE as f32 / (2.0 * radius);
            let on = |p: V3| {
                let v = sub(p, middle);
                let half = SIDE as f32 * 0.5;
                [dot(v, right) * per + half, dot(v, up) * per + half, dot(v, d)]
            };
            let mut near = vec![[f32::MIN; 2]; SIDE * SIDE];
            let flat: Vec<[f32; 3]> = self.points.iter().map(|p| on(*p)).collect();
            let corners = |f: &[u32; 3]| f.map(|c| flat[self.corners[c as usize].point as usize]);
            for (i, f) in self.faces.iter().enumerate() {
                if !two_sided[i] {
                    each_pixel(corners(f), SIDE, |px, w, c| {
                        let z = w[0] * c[0][2] + w[1] * c[1][2] + w[2] * c[2][2];
                        let n = &mut near[px];
                        n[1] = n[1].max(z);
                        if !pane[i] {
                            n[0] = n[0].max(z);
                        }
                    });
                }
            }
            // As far behind the nearest as that may differ within a pixel.
            let slack = 2.5 / per;
            let mut out = Vec::new();
            for (i, f) in self.faces.iter().enumerate() {
                let c = corners(f);
                let turned = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1])
                    - (c[1][1] - c[0][1]) * (c[2][0] - c[0][0]);
                if (turned <= 0.0 && !two_sided[i]) || (d[1] < -0.5 && !lamp[i]) {
                    continue;
                }
                let mid = [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
                // Its middle and near its corners.
                let mut shows = [false; 2];
                for p in std::iter::once(mid)
                    .chain(c.map(|p| [0, 1, 2].map(|k| p[k] * 0.8 + mid[k] * 0.2)))
                {
                    let [x, y] = [p[0], p[1]].map(|v| (v.max(0.0) as usize).min(SIDE - 1));
                    let n = near[y * SIDE + x];
                    shows = [0, 1].map(|k| shows[k] || p[2] >= n[k] - slack);
                }
                if shows[0] || shows[1] {
                    out.push((i as u32, shows));
                }
            }
            out
        };
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(6));
        let mut seen = vec![[false; 2]; self.faces.len()];
        std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..threads)
                .map(|t| {
                    let (views, from) = (&views, &from);
                    scope.spawn(move || {
                        views.iter().skip(t).step_by(threads).map(|d| from(*d)).collect::<Vec<_>>()
                    })
                })
                .collect();
            for (face, shows) in jobs.into_iter().filter_map(|j| j.join().ok()).flatten().flatten()
            {
                let all = &mut seen[face as usize];
                *all = [0, 1].map(|k| all[k] || shows[k]);
            }
        });
        seen
    }

    fn area(&self, face: usize) -> f32 {
        let [a, b, c] = self.corners_of(face);
        let n = cross(sub(b, a), sub(c, a));
        dot(n, n).sqrt() * 0.5
    }

    /// The faces that hang together, one number for each group.
    fn groups(&self, faces: &[usize]) -> Vec<Vec<usize>> {
        let mut up: Vec<u32> = (0..self.points.len() as u32).collect();
        fn top(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        let point = |c: u32| self.corners[c as usize].point;
        for &f in faces {
            let [a, b, c] = self.faces[f].map(point);
            let a = top(&mut up, a);
            for other in [b, c] {
                let o = top(&mut up, other);
                up[o as usize] = a;
            }
        }
        let mut found: HashMap<u32, usize> = HashMap::new();
        let mut out: Vec<Vec<usize>> = Vec::new();
        for &f in faces {
            let t = top(&mut up, point(self.faces[f][0]));
            let k = *found.entry(t).or_insert_with(|| {
                out.push(Vec::new());
                out.len() - 1
            });
            out[k].push(f);
        }
        out
    }

    /// What lies on something else, no thicker than paint, comes out a little:
    /// once both have fewer faces, what is behind it would come through.
    fn lift(&mut self, model: &Model, step: usize) {
        /// Plates and letters, and by how many pixels.
        const ON_TOP: [(&str, f32); 3] = [("plate_text", 1.6), ("plate", 0.8), ("letter", 0.8)];
        let pixel = self.size() * 0.5 / UNTIL[step];
        let kind = |f: usize| {
            let m = model.materials.get(self.of[f])?;
            ON_TOP.iter().position(|(name, _)| m.name.starts_with(name))
        };
        let mut moves = Vec::new();
        for (k, (_, by)) in ON_TOP.iter().enumerate() {
            let faces: Vec<usize> = (0..self.faces.len())
                .filter(|f| self.shows[*f][usize::from(step > 0)] && kind(*f) == Some(k))
                .collect();
            for group in self.groups(&faces) {
                let (mut normal, mut whole) = ([0.0; 3], 0.0);
                for f in &group {
                    let [a, b, c] = self.corners_of(*f);
                    let n = cross(sub(b, a), sub(c, a));
                    (normal, whole) = (add(normal, n), whole + dot(n, n).sqrt());
                }
                // What is round does not lie on anything.
                if dot(normal, normal).sqrt() > whole * 0.3 {
                    moves.push((group, scale(unit(normal), by * pixel)));
                }
            }
        }
        for (group, by) in moves {
            let (mut places, mut done) = (HashMap::new(), HashSet::new());
            for c in group.iter().flat_map(|f| self.faces[*f]).filter(|c| done.insert(*c)) {
                let corner = &mut self.corners[c as usize];
                corner.point = *places.entry(corner.point).or_insert_with(|| {
                    self.points.push(add(self.points[corner.point as usize], by));
                    self.points.len() as u32 - 1
                });
            }
        }
    }

    /// The scene of a version, and what of it is there for the next.
    fn version(&self, model: &Model, step: usize) -> (Scene, Self) {
        let plain = step + 1 == STEPS;
        let leaf = |f: &usize| cuts(model.materials.get(self.of[*f]));
        // Near by one looks through the panes.
        let shown = (0..self.faces.len()).filter(|f| self.shows[*f][usize::from(step > 0)]);
        let (leaves, solid): (Vec<usize>, Vec<usize>) = shown.partition(leaf);
        let area = |of: &[usize]| of.iter().map(|f| self.area(*f)).sum::<f32>();
        if plain && area(&leaves) > 0.4 * (area(&leaves) + area(&solid)) {
            return (self.boards(model), Self::default());
        }
        // What a pixel is where it is drawn largest.
        let pixel = self.size() * 0.5 / UNTIL[step];
        // What is less than two goes, unless that is nearly all there is.
        let large = |g: &[usize], least: f32| {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in g.iter().flat_map(|f| self.corners_of(*f)) {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let d = sub(hi, lo);
            dot(d, d).sqrt() >= pixel * least
        };
        // Lamps shine further than they are large.
        let kind = |f: &usize| Shines::of(model.materials.get(self.of[*f]));
        let shines = |g: &Vec<usize>| g.iter().any(|f| kind(f).is_some());
        let stays = |g: &Vec<usize>| large(g, if shines(g) { 0.6 } else { 2.0 });
        let (mut lamps, mut solid) = (Vec::new(), solid);
        if plain {
            // From far away a lamp or a window is flat: a square will do.
            let mut kinds: Vec<(Option<Shines>, Vec<usize>)> = vec![(None, Vec::new())];
            for f in solid {
                let kind = kind(&f);
                match kinds.iter_mut().find(|(k, _)| *k == kind) {
                    Some((_, all)) => all.push(f),
                    None => kinds.push((kind, vec![f])),
                }
            }
            solid = std::mem::take(&mut kinds[0].1);
            lamps = kinds.iter().flat_map(|(_, faces)| self.groups(faces)).collect();
            lamps = self.near_by(lamps, model);
            lamps = lamps.into_iter().flat_map(|l| self.straight(l, pixel * 3.0)).collect();
            lamps.retain(stays);
        }
        let mut solid = self.groups(&solid);
        solid.retain(stays);
        if plain && lamps.len() > SQUARES {
            solid.append(&mut lamps);
        }
        let solid = solid.concat();
        let most = TRIANGLES[step];
        let whole = (solid.len() + leaves.len()).max(1);
        let for_leaves = if leaves.is_empty() {
            0
        } else {
            (most * leaves.len() / whole).clamp(most / 4, most * 3 / 4).min(leaves.len())
        };
        let mut net = Net::of(self, &solid);
        let colours = plain.then(|| Colours::of(self, model, &solid, &lamps));
        if let Some(c) = &colours {
            net.of.clone_from(&c.of);
            net.on.fill(0);
        }
        net.simplify(most - for_leaves, f64::from(pixel), plain);
        let mut out = Out {
            soup: self,
            model,
            step,
            colours: colours.as_ref(),
            scene: Scene { name: "far".into(), ..Scene::default() },
            pictures: Pictures { most: PIXELS[step.min(PIXELS.len() - 1)], ..Pictures::default() },
            materials: HashMap::new(),
            meshes: Vec::new(),
            known: HashMap::new(),
        };
        let normals = plain.then(|| net.normals());
        for (i, face) in net.faces.iter().enumerate() {
            for (k, c) in face.iter().enumerate() {
                let corner = net.corners[*c as usize];
                let at = net.points[corner.point as usize].map(|v| v as f32);
                match (&colours, &normals) {
                    (Some(colours), Some(normals)) => {
                        let (of, uv) = colours.place(net.of[i]);
                        // One corner for each face and place: normals differ.
                        let corner = Corner { normal: normals[i][k], uv, ..corner };
                        out.put([0, of], (i * 3 + k) as u32, at, &corner);
                    }
                    _ => out.put([net.on[i], net.of[i]], *c, at, &corner),
                }
            }
        }
        if let Some(colours) = &colours {
            let (panes, walls): (Vec<usize>, Vec<usize>) = solid
                .iter()
                .partition(|f| model.materials.get(self.of[**f]).is_some_and(see_through));
            for (i, group) in lamps.iter().enumerate() {
                let kind = Shines::of(model.materials.get(self.of[group[0]]));
                let Some(k) = colours.lamps.iter().position(|l| Some(l.0) == kind) else {
                    continue;
                };
                let (of, uv) = colours.place(1 + k);
                let sides = self.squares(group, pixel * 0.2, &walls, &panes);
                for (s, (corners, normal)) in sides.into_iter().enumerate() {
                    for c in [0, 1, 2, 0, 2, 3] {
                        let corner = Corner { point: 0, normal, uv, uv2: uv };
                        // Numbers no corner of the net has.
                        let key = u32::MAX - ((i * 6 + s) * 4 + c) as u32;
                        out.put([0, of], key, corners[c], &corner);
                    }
                }
            }
        }
        let mut rest = net.soup(self);
        // Of the leaves some stay, larger.
        if for_leaves > 0 {
            let all = self.groups(&leaves);
            let every = (leaves.len() as f32 / for_leaves as f32).max(1.0);
            let larger = every.sqrt().min(3.2);
            let first = net.corners.len() as u32;
            for (i, group) in all.iter().enumerate() {
                // Evenly by chance, the same ones each time.
                let chance = (i as u32).wrapping_mul(2_654_435_761) as f32 / u32::MAX as f32;
                if chance * every >= 1.0 {
                    continue;
                }
                let places: Vec<V3> = group.iter().flat_map(|f| self.corners_of(*f)).collect();
                let sum = places.iter().fold([0.0; 3], |a, p| add(a, *p));
                let middle = scale(sum, 1.0 / places.len() as f32);
                for &f in group {
                    let face = self.faces[f].map(|c| {
                        let at = add(middle, scale(sub(self.place(c), middle), larger));
                        let corner = self.corners[c as usize];
                        out.put([self.on[f], self.of[f]], first + c, at, &corner);
                        rest.points.push(at);
                        let point = rest.points.len() as u32 - 1;
                        rest.corners.push(Corner { point, ..corner });
                        rest.corners.len() as u32 - 1
                    });
                    rest.faces.push(face);
                    rest.of.push(self.of[f]);
                    rest.on.push(self.on[f]);
                }
            }
        }
        rest.shows = if step == 0 { rest.seen(model) } else { vec![[true; 2]; rest.faces.len()] };
        (out.finish(), rest)
    }

    /// Squares that cover some faces, `off` before them, each with the way it
    /// looks: one for what is flat; what is closed gets one on each side from
    /// which nothing hides it (`around`: what may). One behind a lens
    /// (`panes`), which from farther off is taken for solid, is put before it.
    fn squares(
        &self,
        faces: &[usize],
        off: f32,
        around: &[usize],
        panes: &[usize],
    ) -> Vec<([V3; 4], V3)> {
        let (mut normal, mut whole) = ([0.0; 3], 0.0);
        for f in faces {
            let area = self.area(*f);
            whole += area;
            for c in self.faces[*f] {
                normal = add(normal, scale(self.corners[c as usize].normal, area / 3.0));
            }
        }
        let all = || faces.iter().flat_map(|f| self.corners_of(*f));
        let middle = scale(all().fold([0.0; 3], add), 1.0 / all().count().max(1) as f32);
        let one = |normal: V3| {
            let up = if normal[1].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
            let right = unit(cross(up, normal));
            let up = cross(normal, right);
            let reach = |axis: V3| {
                all().fold([f32::MAX, f32::MIN], |[a, b], p| {
                    let v = dot(sub(p, middle), axis);
                    [a.min(v), b.max(v)]
                })
            };
            let ([l, r], [d, u], [_, out]) = (reach(right), reach(up), reach(normal));
            let at = |x: f32, y: f32| {
                add(add(middle, scale(normal, out + off)), add(scale(right, x), scale(up, y)))
            };
            let corners = [at(l, d), at(r, d), at(r, u), at(l, u)];
            let from = corners.into_iter().chain([middle]);
            let lens = from.filter_map(|p| self.hit(panes, p, normal, 0.35)).fold(0.0, f32::max);
            let out = if lens > 0.0 { lens + off } else { 0.0 };
            (corners.map(|c| add(c, scale(normal, out))), normal)
        };
        // Of a closed one the sides cancel out.
        if dot(normal, normal).sqrt() > whole * 0.15 {
            return vec![one(unit(normal))];
        }
        let sides = [1.0, -1.0].map(|v| [[v, 0.0, 0.0], [0.0, v, 0.0], [0.0, 0.0, v]]).concat();
        let free = |way: &V3| self.hit(around, middle, *way, 0.6).is_none();
        sides.into_iter().filter(free).map(one).collect()
    }

    /// How far off a ray leaves the last of some faces, up to `reach`.
    fn hit(&self, faces: &[usize], from: V3, way: V3, reach: f32) -> Option<f32> {
        let mut far: Option<f32> = None;
        for f in faces {
            let [a, b, c] = self.corners_of(*f);
            // Most are nowhere near.
            if (0..3).any(|k| {
                let (lo, hi) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
                let (p, q) = (from[k], from[k] + way[k] * reach);
                hi < p.min(q) || lo > p.max(q)
            }) {
                continue;
            }
            let (e1, e2, s) = (sub(b, a), sub(c, a), sub(from, a));
            let p = cross(way, e2);
            let det = dot(e1, p);
            if det.abs() < 1e-12 {
                continue;
            }
            let u = dot(s, p) / det;
            let q = cross(s, e1);
            let v = dot(way, q) / det;
            let t = dot(e2, q) / det;
            // One through the line between two faces must not slip through.
            if u > -1e-4 && v > -1e-4 && u + v < 1.0001 && t > 0.0 && t < reach {
                far = Some(far.map_or(t, |f| f.max(t)));
            }
        }
        far
    }

    /// Many small lamps side by side are one from farther off.
    fn near_by(&self, groups: Vec<Vec<usize>>, model: &Model) -> Vec<Vec<usize>> {
        const GAP: f32 = 0.06;
        let kind = |g: &[usize]| Shines::of(model.materials.get(self.of[g[0]]));
        type Box = [V3; 2];
        let around = |g: &[usize]| {
            g.iter().flat_map(|f| self.corners_of(*f)).fold([[f32::MAX; 3], [f32::MIN; 3]], grow)
        };
        fn grow([lo, hi]: Box, p: V3) -> Box {
            [[0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))]
        }
        let mut out: Vec<(Option<Shines>, Box, Vec<usize>)> = Vec::new();
        for group in groups {
            let (kind, mut its, mut faces) = (kind(&group), around(&group), group);
            // Rooms were put together already, by their windows.
            if !matches!(kind, Some(Shines::Window(_))) {
                // It may close the gap between others.
                while let Some(i) = out.iter().position(|(k, [lo, hi], _)| {
                    *k == kind && (0..3).all(|k| its[0][k] - hi[k] < GAP && lo[k] - its[1][k] < GAP)
                }) {
                    let (_, [lo, hi], more) = out.swap_remove(i);
                    its = grow(grow(its, lo), hi);
                    faces.extend(more);
                }
            }
            out.push((kind, its, faces));
        }
        out.into_iter().map(|(_, _, faces)| faces).collect()
    }

    /// A lamp that runs around a corner, in parts that are nearly flat, each
    /// not much shorter than `least` metres.
    fn straight(&self, faces: Vec<usize>, least: f32) -> Vec<Vec<usize>> {
        let (mut lo, mut hi, mut normal) = ([f32::MAX; 3], [f32::MIN; 3], [0.0; 3]);
        for f in &faces {
            let c = self.corners_of(*f);
            normal = add(normal, cross(sub(c[1], c[0]), sub(c[2], c[0])));
            for p in c {
                lo = [0, 1, 2].map(|k| lo[k].min(p[k]));
                hi = [0, 1, 2].map(|k| hi[k].max(p[k]));
            }
        }
        let size = sub(hi, lo);
        let along = (0..3).max_by(|a, b| size[*a].total_cmp(&size[*b])).unwrap_or(0);
        let normal = unit(normal);
        let deep = |[a, b]: [f32; 2], p: V3| [a.min(dot(p, normal)), b.max(dot(p, normal))];
        let [near, far] =
            (faces.iter().flat_map(|f| self.corners_of(*f))).fold([f32::MAX, f32::MIN], deep);
        if size[along] < least * 2.0 || far - near < size[along] * 0.05 {
            return vec![faces];
        }
        let middle = (lo[along] + hi[along]) * 1.5;
        let first = |f: &usize| self.corners_of(*f).iter().map(|p| p[along]).sum::<f32>() < middle;
        let (a, b): (Vec<usize>, Vec<usize>) = faces.into_iter().partition(first);
        if a.is_empty() || b.is_empty() {
            return vec![[a, b].concat()];
        }
        [a, b].into_iter().flat_map(|part| self.straight(part, least)).collect()
    }

    /// The lenses of lamps, now that nobody looks through a pane any more:
    /// each has its own colour, and where a lamp is right behind it, it shines
    /// itself, all of it together as bright as the lamp. The faces that do,
    /// and of the lamps those that have such a lens.
    fn lenses(&mut self, model: &mut Model) -> Vec<bool> {
        /// No lamp is deeper behind its lens, in metres.
        const DEEP: f32 = 0.35;
        let mut done = vec![false; self.faces.len()];
        let of = |f: usize| model.materials.get(self.of[f]);
        let faces = 0..self.faces.len();
        let lenses: Vec<usize> = (faces.clone())
            .filter(|f| self.shows[*f][1] && of(*f).is_some_and(|m| is_lens(m) && m.lamp.is_none()))
            .collect();
        let lamps: Vec<(usize, V3)> = faces
            .filter(|f| {
                self.shows[*f][0] && of(*f).is_some_and(|m| m.lamp.is_some() && !see_through(m))
            })
            .map(|f| (f, scale(self.corners_of(f).into_iter().fold([0.0; 3], add), 1.0 / 3.0)))
            .collect();
        // A lamp is seen a little larger than it is.
        let round = self.size() * 0.5 / UNTIL[1];
        let normal = |f: usize| {
            let [a, b, c] = self.corners_of(f);
            unit(cross(sub(b, a), sub(c, a)))
        };
        // The lamp of each lens' face, and of each pair of materials how much
        // there is of the lamp and of the lens.
        let mut behind: Vec<Option<usize>> = vec![None; lenses.len()];
        let mut much: HashMap<(usize, usize), [f32; 2]> = HashMap::new();
        let mut nearest = vec![(f32::MAX, 0); lamps.len()];
        for (i, &lens) in lenses.iter().enumerate() {
            let (c, n) = (self.corners_of(lens), normal(lens));
            let mut best = round;
            for (k, (f, p)) in lamps.iter().enumerate() {
                let v = sub(*p, c[0]);
                let deep = -dot(v, n);
                // It may even come out a little, for neither is quite in its
                // place any more.
                if !(-round..DEEP).contains(&deep) {
                    continue;
                }
                // How far beside the face it is.
                let on = add(v, scale(n, deep));
                let beside = (0..3)
                    .map(|k| {
                        let (a, b) = (sub(c[k], c[0]), sub(c[(k + 1) % 3], c[0]));
                        dot(sub(on, a), unit(cross(sub(b, a), n)))
                    })
                    .fold(0.0, f32::max);
                if beside < round && beside + deep * 0.1 < nearest[k].0 {
                    nearest[k] = (beside + deep * 0.1, lens);
                    done[*f] = true;
                }
                if beside < best {
                    best = beside;
                    behind[i] = Some(self.of[*f]);
                }
            }
            if let Some(lamp) = behind[i] {
                much.entry((lamp, self.of[lens])).or_default()[1] += self.area(lens);
            }
        }
        for ((f, _), (beside, lens)) in lamps.iter().zip(&nearest) {
            if *beside < f32::MAX {
                let turned = dot(normal(*f), normal(*lens)).max(0.0);
                let one = much.entry((self.of[*f], self.of[*lens])).or_default();
                one[0] += self.area(*f) * turned;
            }
        }
        for (f, _) in lamps.iter().filter(|(f, _)| done[*f]) {
            self.shows[*f] = [false; 2];
        }
        let mut made: HashMap<(Option<usize>, usize), usize> = HashMap::new();
        for (lens, lamp) in lenses.into_iter().zip(behind) {
            let pane = self.of[lens];
            self.of[lens] = *made.entry((lamp, pane)).or_insert_with(|| {
                let pane = &model.materials[pane];
                let mut one = pane.clone();
                if let Some(lamp) = lamp {
                    let [lit, all] = much.get(&(lamp, self.of[lens])).copied().unwrap_or_default();
                    let part = (lit / all.max(1e-9)).clamp(0.06, 1.0);
                    let lamp = &model.materials[lamp];
                    one.name.clone_from(&lamp.name);
                    one.emissive = lamp.emissive.map(|v| v * part);
                    one.lamp = lamp.lamp.map(|l| dimmed(&l, part));
                }
                // Behind it there are mirrors and dark corners.
                let [r, g, b, _] = pane.base_color;
                one.base_color = [r * 0.5, g * 0.5, b * 0.5, 1.0];
                (one.transmission, one.roughness) = (0.0, one.roughness.max(0.12));
                self.new_material(model, one)
            });
            done[lens] = true;
        }
        done
    }

    /// One more material. Faces without any have the number after the last.
    fn new_material(&mut self, model: &mut Model, one: Material) -> usize {
        let new = model.materials.len();
        self.of.iter_mut().filter(|m| **m == new).for_each(|m| *m = new + 1);
        model.materials.push(one);
        new
    }

    /// Lamps behind a dark pane are put before it as squares; so are many
    /// small ones side by side. Not those of which a part is `done`.
    fn lamps_out(&mut self, model: &mut Model, done: &[bool]) {
        /// How much of it one sees through the pane, off and on.
        const DIM: [f32; 2] = [0.1, 0.5];
        let of = |f: usize| model.materials.get(self.of[f]);
        let is_lamp = |f: usize| Shines::of(of(f)).is_some_and(|s| !matches!(s, Shines::Window(_)));
        let all = 0..self.faces.len();
        let behind = |f: &usize| is_lamp(*f) && self.shows[*f][0] && !self.shows[*f][1];
        let lamps: Vec<usize> =
            all.clone().filter(|f| is_lamp(*f) && (done[*f] || self.shows[*f][0])).collect();
        if lamps.is_empty() {
            return;
        }
        let (panes, solid): (Vec<usize>, Vec<usize>) = all
            .filter(|f| Shines::of(of(*f)).is_none() && !cuts(of(*f)))
            .partition(|f| of(*f).is_some_and(see_through));
        let small = self.size() * 0.5 / UNTIL[1] * 0.5;
        let mut squares = Vec::new();
        let mut groups = self.groups(&lamps);
        groups.retain(|g| !g.iter().any(|f| done[*f]));
        let groups = self.near_by(groups, model).into_iter();
        let one = |g: &Vec<usize>| g.iter().any(behind) || self.groups(g).len() > 3;
        let groups = groups.filter(one).flat_map(|g| self.straight(g, small * 8.0));
        for group in groups.take(SQUARES) {
            let dim = group.iter().any(behind);
            let (f, first) = (group[0], self.corners[self.faces[group[0]][0] as usize]);
            for (corners, normal) in self.squares(&group, small * 0.1, &solid, &panes) {
                if dot(sub(corners[2], corners[0]), sub(corners[2], corners[0])).sqrt() < small {
                    continue;
                }
                squares.push((corners, normal, f, first, dim));
            }
        }
        let mut dark: HashMap<usize, usize> = HashMap::new();
        for (corners, normal, f, first, dim) in squares {
            let lamp = self.of[f];
            let of = if dim && lamp < model.materials.len() {
                *dark.entry(lamp).or_insert_with(|| {
                    let mut one = model.materials[lamp].clone();
                    let [r, g, b, a] = one.base_color;
                    one.base_color = [r * DIM[0], g * DIM[0], b * DIM[0], a];
                    one.emissive = one.emissive.map(|v| v * DIM[1]);
                    one.lamp = one.lamp.map(|l| dimmed(&l, DIM[1]));
                    self.new_material(model, one)
                })
            } else {
                lamp
            };
            let at = self.corners.len() as u32;
            for p in corners {
                self.points.push(p);
                let point = self.points.len() as u32 - 1;
                self.corners.push(Corner { point, normal, ..first });
            }
            for face in [[at, at + 1, at + 2], [at, at + 2, at + 3]] {
                self.faces.push(face);
                self.of.push(of);
                self.on.push(self.on[f]);
                self.shows.push([true; 2]);
            }
        }
    }

    /// A plant from far away: pictures of it from two sides on boards that
    /// cross, and one from above that lies across them.
    fn boards(&self, model: &Model) -> Scene {
        let mut picture = Texture {
            width: 2 * BOARD as u32,
            height: 2 * BOARD as u32,
            rgba: vec![0; 16 * BOARD * BOARD],
        };
        let mut mesh = SceneMesh { name: "far".into(), ..SceneMesh::default() };
        let middle = scale(add(self.lo, self.hi), 0.5);
        let half = scale(sub(self.hi, self.lo), 0.5);
        let sides: [(V3, V3, V3); 3] = [
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ];
        for (k, (right, up, ahead)) in sides.into_iter().enumerate() {
            let reach = |axis: V3| dot(axis.map(f32::abs), half).max(1e-3);
            let (wide, high) = (reach(right), reach(up));
            let (x, y) = (k % 2 * BOARD, k / 2 * BOARD);
            self.portrait(model, [right, up, ahead], [wide, high], &mut picture, [x, y]);
            let first = mesh.positions.len() as u32;
            for [a, b] in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]] {
                let mut at = add(middle, add(scale(right, a * wide), scale(up, b * high)));
                if k == 2 {
                    // The one from above lies where the crown is widest.
                    at[1] = self.lo[1] + (self.hi[1] - self.lo[1]) * 0.55;
                }
                mesh.positions.push(at);
                // Round as a crown is, and lit from above.
                let round = add(scale(right, a * 0.7), scale(up, b * 0.35));
                mesh.normals.push(unit(add(add(round, scale(ahead, 0.25)), [0.0, 0.75, 0.0])));
                let edge = 0.5 / BOARD as f32;
                let on = |v: f32, from: usize| {
                    (from as f32 / BOARD as f32 + (v * 0.5 + 0.5).clamp(edge, 1.0 - edge)) * 0.5
                };
                mesh.uvs.push([on(a, x), on(-b, y)]);
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
        }
        spread(&mut picture);
        let material = SceneMaterial {
            name: "far".into(),
            base_color: [1.0; 4],
            base_color_texture: Some(0),
            roughness: 0.9,
            cutoff: 0.4,
            double_sided: true,
            ..SceneMaterial::default()
        };
        Scene {
            name: "far".into(),
            textures: vec![encoded("far", &picture)],
            materials: vec![material],
            nodes: vec![SceneNode {
                name: "body".into(),
                meshes: vec![mesh],
                ..SceneNode::default()
            }],
            ..Scene::default()
        }
    }

    /// Draws it from one side into a square of `to`.
    fn portrait(
        &self,
        model: &Model,
        [right, up, ahead]: [V3; 3],
        [wide, high]: [f32; 2],
        to: &mut Texture,
        [x0, y0]: [usize; 2],
    ) {
        const FINE: usize = 4;
        const SIDE: usize = BOARD * FINE;
        let middle = scale(add(self.lo, self.hi), 0.5);
        let mut near = vec![f32::MIN; SIDE * SIDE];
        let mut shown = vec![[0.0f32; 3]; SIDE * SIDE];
        let half = SIDE as f32 * 0.5;
        let on = |p: V3| {
            let v = sub(p, middle);
            [dot(v, right) / wide * half + half, half - dot(v, up) / high * half, dot(v, ahead)]
        };
        for (i, face) in self.faces.iter().enumerate() {
            let c = face.map(|c| on(self.place(c)));
            let own = face.map(|c| self.corners[c as usize]);
            let material = model.materials.get(self.of[i]);
            each_pixel(c, SIDE, |px, w, c| {
                let z = w[0] * c[0][2] + w[1] * c[1][2] + w[2] * c[2][2];
                if z <= near[px] {
                    return;
                }
                let mid = |of: fn(&Corner) -> [f32; 2]| {
                    let at = own.each_ref().map(of);
                    [0, 1].map(|k| w[0] * at[0][k] + w[1] * at[1][k] + w[2] * at[2][k])
                };
                let (rgb, there) = colour_of(model, material, mid(|c| c.uv), mid(|c| c.uv2));
                if there {
                    near[px] = z;
                    // Deep in the crown it is darker.
                    let deep =
                        (z / dot(ahead.map(f32::abs), sub(self.hi, self.lo)) + 0.5).clamp(0.0, 1.0);
                    shown[px] = scale(rgb, 0.5 + 0.5 * deep);
                }
            });
        }
        for y in 0..BOARD {
            for x in 0..BOARD {
                let (mut sum, mut n) = ([0.0; 3], 0);
                for fine in 0..FINE * FINE {
                    let px = (y * FINE + fine / FINE) * SIDE + x * FINE + fine % FINE;
                    if near[px] > f32::MIN {
                        sum = add(sum, shown[px]);
                        n += 1;
                    }
                }
                let at = ((y0 + y) * to.width as usize + x0 + x) * 4;
                if n > 0 {
                    let [r, g, b] = scale(sum, 1.0 / n as f32).map(srgb);
                    let there = (n * 255 / (FINE * FINE)) as u8;
                    to.rgba[at..at + 4].copy_from_slice(&[r, g, b, there]);
                }
            }
        }
    }
}

/// The light of a room behind a window (linear).
const ROOM: [f32; 3] = [2.1, 1.38, 0.70];
/// The windows of a house are of one of these, by chance: at night some of
/// them are lit and some are not.
pub const LOTS: [&str; 3] = ["window_a", "window_b", "window_c"];

fn windows(model: &mut Model, s: &mut Soup) {
    let drives = |m: &Material| {
        let gives = |l: &crate::Lamp| {
            LampFunction::ALL.iter().any(|f| *f != LampFunction::Day && l.gives(*f).is_some())
        };
        m.lamp.as_ref().is_some_and(gives)
    };
    let [x, y, z] = sub(s.hi, s.lo);
    if !s.wheels.is_empty() || x.min(z) < 2.5 || y < 2.4 || model.materials.iter().any(drives) {
        return;
    }
    let none = model.materials.len();
    let pane = |i: usize| {
        let of = model.materials.get(i);
        of.is_some_and(|m| see_through(m) && m.lamp.is_none() && m.metallic < 1.0 && !cuts(of))
    };
    let faces: Vec<usize> = (0..s.faces.len()).filter(|f| pane(s.of[*f])).collect();
    // The panes, each with the box around it, from west to east.
    let mut panes: Vec<([V3; 2], Vec<usize>)> = (s.groups(&faces).into_iter())
        .map(|g| {
            let all = g.iter().flat_map(|f| s.corners_of(*f));
            let round = all.fold([[f32::MAX; 3], [f32::MIN; 3]], |[lo, hi], p| {
                [[0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))]
            });
            (round, g)
        })
        .collect();
    panes.sort_by(|a, b| a.0[0][0].total_cmp(&b.0[0][0]));
    // Those with no more than a bar between them are one window.
    const BAR: f32 = 0.16;
    let mut of: Vec<usize> = (0..panes.len()).collect();
    for i in 0..panes.len() {
        for j in i + 1..panes.len() {
            let ([_, hi], [lo, _]) = (panes[i].0, panes[j].0);
            if lo[0] > hi[0] + BAR {
                break;
            }
            let beside = |k: usize| {
                panes[j].0[0][k] < panes[i].0[1][k] + BAR
                    && panes[i].0[0][k] < panes[j].0[1][k] + BAR
            };
            if beside(1) && beside(2) && of[i] != of[j] {
                let (from, to) = (of[j].max(of[i]), of[j].min(of[i]));
                of.iter_mut().filter(|o| **o == from).for_each(|o| *o = to);
            }
        }
    }
    // A front all of glass has many rooms behind it.
    let mut whole: HashMap<usize, [V3; 2]> = HashMap::new();
    for (i, (round, _)) in panes.iter().enumerate() {
        let all = whole.entry(of[i]).or_insert(*round);
        *all = [
            [0, 1, 2].map(|k| all[0][k].min(round[0][k])),
            [0, 1, 2].map(|k| all[1][k].max(round[1][k])),
        ];
    }
    let room = |i: usize| -> V3 {
        let [lo, hi] = whole[&of[i]];
        let d = sub(hi, lo);
        if d[0].max(d[2]) < 5.0 && d[1] < 3.6 {
            return lo;
        }
        let at = scale(add(panes[i].0[0], panes[i].0[1]), 0.5);
        [0, 1, 2].map(|k| (at[k] / [3.6, 3.3, 3.6][k]).floor() * 7.0)
    };
    // What has no material keeps none, though there will be more of them.
    s.of.iter_mut().filter(|m| **m == none).for_each(|m| *m = usize::MAX);
    let mut made: HashMap<(usize, usize), usize> = HashMap::new();
    for (i, (_, faces)) in panes.iter().enumerate() {
        let at = room(i).map(|v| (v * 8.0).round() as i64 as u32);
        let chance = at.iter().fold(77u32, |a, v| {
            let a = (a ^ v).wrapping_mul(0x85eb_ca6b);
            let a = (a ^ (a >> 13)).wrapping_mul(0xc2b2_ae35);
            a ^ (a >> 16)
        });
        let lot = chance as usize % LOTS.len();
        for &f in faces {
            s.of[f] = *made.entry((s.of[f], lot)).or_insert_with(|| {
                let mut m = model.materials[s.of[f]].clone();
                m.name = LOTS[lot].into();
                m.lamp = Some(crate::Lamp::default().with(LampFunction::Day, ROOM));
                model.materials.push(m);
                model.materials.len() - 1
            });
        }
    }
    let end = model.materials.len();
    s.of.iter_mut().filter(|m| **m == usize::MAX).for_each(|m| *m = end);
}

/// The wheels of a model and, for each bone, the one it belongs to.
fn wheels(model: &Model, found: &mut Vec<(String, V3)>) -> Vec<Option<usize>> {
    let parent = |b: usize| model.bones[b].parent.filter(|p| *p < model.bones.len());
    (0..model.bones.len())
        .map(|bone| {
            let mut at = Some(bone);
            // Files with a ring of parents do not hold this up.
            for _ in 0..model.bones.len() {
                let name = &model.bones[at?].name;
                if name.starts_with("wheel") {
                    if let Some(i) = found.iter().position(|w| w.0 == *name) {
                        return Some(i);
                    }
                    let (mut m, mut up) = (model.bones[at?].rest, at);
                    while let Some(p) = up.filter(|b| model.bones[*b].inherit).and_then(parent) {
                        m = mul(&model.bones[p].rest, &m);
                        up = Some(p);
                    }
                    let m = mul(&model.root, &m);
                    found.push((name.clone(), [m[3][0], m[3][1], m[3][2]]));
                    return Some(found.len() - 1);
                }
                at = parent(at?);
            }
            None
        })
        .collect()
}

fn mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    b.map(|c| [0, 1, 2, 3].map(|r| (0..4).map(|k| a[k][r] * c[k]).sum()))
}

/// A version as it is put together.
struct Out<'a> {
    soup: &'a Soup,
    model: &'a Model,
    step: usize,
    colours: Option<&'a Colours>,
    scene: Scene,
    pictures: Pictures,
    /// The number in the file of each material that is there.
    materials: HashMap<usize, usize>,
    /// Each with the wheel and the material it is of.
    meshes: Vec<([usize; 2], SceneMesh)>,
    known: HashMap<([usize; 2], u32), u32>,
}

impl Out<'_> {
    /// Another corner of a mesh, `key` its number there.
    fn put(&mut self, of: [usize; 2], key: u32, at: V3, c: &Corner) {
        let (scene, model) = (&mut self.scene, self.model);
        let material = *self.materials.entry(of[1]).or_insert_with(|| {
            scene.materials.push(match self.colours {
                Some(colours) => colours.material(of[1], &mut scene.textures),
                None => self.pictures.material(model, of[1], self.step, &mut scene.textures),
            });
            scene.materials.len() - 1
        });
        let k = self.meshes.iter().position(|m| m.0 == of).unwrap_or_else(|| {
            let mesh = SceneMesh { name: "far".into(), material, ..SceneMesh::default() };
            self.meshes.push((of, mesh));
            self.meshes.len() - 1
        });
        let mesh = &mut self.meshes[k].1;
        let i = *self.known.entry((of, key)).or_insert_with(|| {
            // A wheel's lie around its hub.
            let hub = of[0].checked_sub(1).map_or([0.0; 3], |w| self.soup.wheels[w].1);
            mesh.positions.push(sub(at, hub));
            mesh.normals.push(unit(c.normal));
            mesh.uvs.push(c.uv);
            if scene.materials[material].tiled {
                mesh.uvs2.push(c.uv2);
            }
            mesh.positions.len() as u32 - 1
        });
        mesh.indices.push(i);
    }

    fn finish(mut self) -> Scene {
        self.meshes.sort_by_key(|m| m.0);
        for ([on, _], mesh) in self.meshes {
            let (name, translation) = match on.checked_sub(1) {
                Some(w) => self.soup.wheels[w].clone(),
                None => ("body".into(), [0.0; 3]),
            };
            match self.scene.nodes.iter_mut().find(|n| n.name == name) {
                Some(node) => node.meshes.push(mesh),
                None => self.scene.nodes.push(SceneNode {
                    name,
                    translation,
                    meshes: vec![mesh],
                    ..SceneNode::default()
                }),
            }
        }
        self.scene
    }
}

/// Colours run on where nothing is, so that no dark rim shows.
fn spread(t: &mut Texture) {
    let (w, h) = (t.width as usize, t.height as usize);
    for _ in 0..12 {
        let old = t.rgba.clone();
        for y in 0..h {
            for x in 0..w {
                let at = (y * w + x) * 4;
                if old[at..at + 3] != [0; 3] || old[at + 3] > 0 {
                    continue;
                }
                let beside = [(0, 1), (2, 1), (1, 0), (1, 2)].into_iter().filter_map(|(a, b)| {
                    let (x, y) = ((x + a).checked_sub(1)?, (y + b).checked_sub(1)?);
                    let at = (y * w + x) * 4;
                    (x < w && y < h && old[at..at + 3] != [0; 3]).then_some(at)
                });
                if let Some(from) = beside.into_iter().next() {
                    t.rgba.copy_within(from..from + 3, at);
                }
            }
        }
    }
}

/// Calls `f` with every pixel of a square picture whose middle a triangle
/// covers, and how near it is to each corner.
fn each_pixel(c: [[f32; 3]; 3], side: usize, mut f: impl FnMut(usize, [f32; 3], &[[f32; 3]; 3])) {
    let turned =
        (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[1][1] - c[0][1]) * (c[2][0] - c[0][0]);
    if turned.abs() < 1e-9 {
        return;
    }
    let most = (side - 1) as f32;
    let lo = [0, 1].map(|k| c[0][k].min(c[1][k]).min(c[2][k]).floor().clamp(0.0, most) as usize);
    let hi = [0, 1].map(|k| c[0][k].max(c[1][k]).max(c[2][k]).ceil().clamp(0.0, most) as usize);
    for y in lo[1]..=hi[1] {
        for x in lo[0]..=hi[0] {
            let p = [x as f32 + 0.5, y as f32 + 0.5];
            let edge = |a: usize, b: usize| {
                ((c[b][0] - c[a][0]) * (p[1] - c[a][1]) - (c[b][1] - c[a][1]) * (p[0] - c[a][0]))
                    / turned
            };
            let w = [edge(1, 2), edge(2, 0), edge(0, 1)];
            if w.iter().all(|v| *v >= 0.0) {
                f(y * side + x, w, &c);
            }
        }
    }
}

fn texel(t: &Texture, uv: [f32; 2]) -> [u8; 4] {
    let on = |v: f32, n: u32| ((v.rem_euclid(1.0) * n as f32) as u32).min(n.max(1) - 1) as usize;
    let at = (on(uv[1], t.height) * t.width as usize + on(uv[0], t.width)) * 4;
    t.rgba.get(at..at + 4).map_or([255; 4], |p| [p[0], p[1], p[2], p[3]])
}

/// Its linear colour there, and whether there is anything.
fn colour_of(
    model: &Model,
    material: Option<&Material>,
    uv: [f32; 2],
    uv2: [f32; 2],
) -> (V3, bool) {
    let Some(m) = material else { return ([0.6; 3], true) };
    let own = if m.tiled { uv2 } else { uv };
    let picture = |slot: Option<usize>| slot.and_then(|i| model.textures.get(i));
    let mut rgb = [m.base_color[0], m.base_color[1], m.base_color[2]];
    let mut there = true;
    if let Some(t) = picture(m.base_color_texture) {
        let [r, g, b, a] = texel(t, own.map(|v| v * m.base_color_uv));
        let seen = [r, g, b].map(|v| linear(f32::from(v) / 255.0));
        rgb = [0, 1, 2].map(|k| rgb[k] * seen[k]);
        there = m.cutoff <= 0.0 || f32::from(a) / 255.0 * m.base_color[3] >= m.cutoff;
    }
    if let Some(t) = picture(m.stain_texture) {
        let [r, g, b, _] = texel(t, uv);
        let on = [r, g, b].map(|v| linear(f32::from(v) / 255.0) / crate::CLEAN_STAIN);
        rgb = [0, 1, 2].map(|k| rgb[k] * on[k]);
    }
    if let Some(t) = picture(m.occlusion_texture) {
        // The far version has no sky light of its own.
        rgb = scale(rgb, 0.35 + 0.65 * f32::from(texel(t, uv)[0]) / 255.0);
    }
    (rgb, there)
}

fn encoded(name: &str, t: &Texture) -> SceneTexture {
    let whole = t.rgba.as_chunks::<4>().0.iter().all(|p| p[3] >= 250);
    let mut bytes = std::io::Cursor::new(Vec::new());
    let done = if whole {
        let rgb: Vec<u8> =
            t.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 88)
            .encode(&rgb, t.width, t.height, image::ExtendedColorType::Rgb8)
            .is_ok()
    } else {
        image::RgbaImage::from_raw(t.width, t.height, t.rgba.clone())
            .is_some_and(|i| i.write_to(&mut bytes, image::ImageFormat::Png).is_ok())
    };
    let mime = if whole && done { "image/jpeg" } else { "image/png" };
    SceneTexture { name: name.into(), bytes: bytes.into_inner(), mime }
}

/// The pictures of a version, smaller than the model's.
#[derive(Default)]
struct Pictures {
    /// So many pixels a side at most.
    most: u32,
    known: HashMap<usize, usize>,
}

impl Pictures {
    fn slot(
        &mut self,
        model: &Model,
        slot: Option<usize>,
        to: &mut Vec<SceneTexture>,
    ) -> Option<usize> {
        let slot = slot?;
        let t = model.textures.get(slot).filter(|t| t.width > 0 && t.height > 0)?;
        Some(*self.known.entry(slot).or_insert_with(|| {
            let mut small = Texture { width: t.width, height: t.height, rgba: t.rgba.clone() };
            while small.width.max(small.height) > self.most {
                small = halved(&small);
            }
            to.push(encoded(&format!("far {slot}"), &small));
            to.len() - 1
        }))
    }

    fn material(
        &mut self,
        model: &Model,
        of: usize,
        step: usize,
        to: &mut Vec<SceneTexture>,
    ) -> SceneMaterial {
        let Some(m) = model.materials.get(of) else {
            return SceneMaterial { name: "plain".into(), ..SceneMaterial::default() };
        };
        let near = step == 0;
        let rough = self.slot(model, m.metal_rough_texture, to);
        let [r, g, b, a] = m.base_color;
        // A dark pane: what is behind it is not there any more.
        let dark = !near && see_through(m);
        let base_color = if dark { [r * 0.05, g * 0.05, b * 0.055, 1.0] } else { [r, g, b, a] };
        let strongest = m.emissive.into_iter().fold(1.0, f32::max);
        SceneMaterial {
            name: m.name.clone(),
            base_color,
            base_color_texture: self.slot(model, m.base_color_texture, to),
            base_color_uv: m.base_color_uv,
            metallic: m.metallic,
            roughness: m.roughness,
            metal_rough_texture: rough,
            metal_rough_uv: m.metal_rough_uv,
            normal_texture: if near { self.slot(model, m.normal_texture, to) } else { None },
            normal_scale: m.normal_scale,
            occlusion_texture: self.slot(model, m.occlusion_texture, to),
            emissive: m.emissive.map(|v| v / strongest),
            emissive_strength: strongest,
            emissive_texture: self.slot(model, m.emissive_texture, to),
            clearcoat: m.clearcoat,
            clearcoat_roughness: m.clearcoat_roughness,
            clearcoat_texture: rough.filter(|_| m.coat_in_red),
            ior: m.ior,
            transmission: if near { m.transmission } else { 0.0 },
            cutoff: m.cutoff,
            blend: near && a < 0.999 && m.cutoff <= 0.0,
            double_sided: m.cutoff > 0.0,
            surface: m.surface.name(),
            flakes: if near { m.flakes } else { 0.0 },
            flake_size: m.flake_size,
            wear_uv: m.wear_uv,
            paint: m.paint,
            lamp: m.lamp.as_ref().map(lamp),
            tiled: m.tiled,
            stain_texture: self.slot(model, m.stain_texture, to),
            plant: (m.soft != [0.0; 3]).then(|| ScenePlant {
                kind: "leaf",
                through: m.soft,
                under: [1.0; 3],
                ..ScenePlant::default()
            }),
        }
    }
}

fn light(l: &crate::LampLight) -> SceneLight {
    SceneLight {
        kind: l.shape.name(),
        group: l.function.name(),
        p: l.points.clone(),
        r: l.radius,
        dir: l.dir,
    }
}

fn lamp(l: &crate::Lamp) -> SceneLamp {
    SceneLamp {
        side: l.side.name(),
        gives: LampFunction::ALL
            .into_iter()
            .filter_map(|f| Some((f.name(), l.gives(f)?)))
            .collect(),
    }
}

fn halved(t: &Texture) -> Texture {
    let (w, h) = (t.width as usize, t.height as usize);
    let (width, height) = ((w / 2).max(1), (h / 2).max(1));
    let texels = t.rgba.as_chunks::<4>().0;
    let mut rgba = vec![[0u8; 4]; width * height];
    let whole = texels.iter().all(|p| p[3] == 255);
    for (y, row) in rgba.chunks_exact_mut(width).enumerate() {
        let rows = [y * 2, y * 2 + 1].map(|y| {
            let y = y.min(h - 1);
            &texels[y * w..(y + 1) * w]
        });
        for (x, out) in row.iter_mut().enumerate() {
            let (a, b) = ((x * 2).min(w - 1), (x * 2 + 1).min(w - 1));
            let four = [rows[0][a], rows[0][b], rows[1][a], rows[1][b]];
            if whole {
                let sum = |k: usize| four.iter().map(|p| u32::from(p[k])).sum::<u32>();
                *out = [0, 1, 2, 3].map(|k| ((sum(k) + 2) / 4) as u8);
                continue;
            }
            // Colours count as much as there is of them.
            let there: u32 = four.iter().map(|p| u32::from(p[3])).sum();
            let sum = |k: usize| {
                let much = |p: &[u8; 4]| if there > 0 { u32::from(p[3]) } else { 1 };
                four.iter().map(|p| u32::from(p[k]) * much(p)).sum::<u32>()
            };
            let of = if there > 0 { there } else { 4 };
            *out = [sum(0) / of, sum(1) / of, sum(2) / of, there / 4].map(|v| v.min(255) as u8);
        }
    }
    Texture { width: width as u32, height: height as u32, rgba: rgba.into_flattened() }
}

/// The colours of the version without pictures: one small picture has them
/// all. What a vehicle is painted with keeps a material of its own, so that it
/// can be painted anew.
struct Colours {
    /// The class of each face: 0 the paint, else one more than the number of
    /// its colour.
    of: Vec<usize>,
    paint: Option<SceneMaterial>,
    /// What shines at night, each kind of lamp once.
    lamps: Vec<(Shines, SceneMaterial)>,
    /// Colour and roughness of each.
    all: Vec<Swatch>,
}

/// A lamp that gives so much of its light.
fn dimmed(l: &crate::Lamp, part: f32) -> crate::Lamp {
    let some = |all: crate::Lamp, f| match l.gives(f) {
        Some(rgb) => all.with(f, rgb.map(|v| v * part)),
        None => all,
    };
    LampFunction::ALL.into_iter().fold(crate::Lamp::new(l.side), some)
}

/// A kind of lamp as one tells them apart from far away.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shines {
    Front,
    Rear,
    Window(usize),
    Street,
    /// Writing that glows in a colour.
    Sign,
}

impl Shines {
    fn of(m: Option<&Material>) -> Option<Self> {
        let m = m?;
        let gives = |f| m.lamp.as_ref().is_some_and(|l| l.gives(f).is_some());
        if let Some(i) = LOTS.iter().position(|n| *n == m.name) {
            Some(Self::Window(i))
        } else if gives(LampFunction::Beam) {
            Some(Self::Front)
        } else if gives(LampFunction::Tail) || gives(LampFunction::Brake) {
            Some(Self::Rear)
        } else {
            let day = m.lamp.as_ref().and_then(|l| l.gives(LampFunction::Day))?;
            let [least, most] = [f32::min, f32::max].map(|of| day.into_iter().reduce(of));
            Some(if least < most.map(|v| v * 0.3) { Self::Sign } else { Self::Street })
        }
    }
}

type Swatch = ([u8; 3], [u8; 2]);

/// The side of that small picture.
const PALETTE: usize = 16;

impl Colours {
    fn of(soup: &Soup, model: &Model, faces: &[usize], lamps: &[Vec<usize>]) -> Self {
        // The paint that covers most.
        let mut area = vec![0.0f32; model.materials.len() + 1];
        let mut colour = vec![[0.0f32; 3]; model.materials.len() + 1];
        let seen: Vec<V3> = faces
            .iter()
            .map(|&f| {
                let material = model.materials.get(soup.of[f]);
                let c = soup.faces[f].map(|c| soup.corners[c as usize]);
                let mid = |w: [f32; 3], of: fn(&Corner) -> [f32; 2]| {
                    let at = c.each_ref().map(of);
                    [0, 1].map(|k| w[0] * at[0][k] + w[1] * at[1][k] + w[2] * at[2][k])
                };
                let places = [
                    [1.0 / 3.0; 3],
                    [0.7, 0.15, 0.15],
                    [0.15, 0.7, 0.15],
                    [0.15, 0.15, 0.7],
                    [0.45, 0.45, 0.1],
                    [0.1, 0.45, 0.45],
                    [0.45, 0.1, 0.45],
                ];
                let sum = places.iter().fold([0.0; 3], |a, w| {
                    add(a, colour_of(model, material, mid(*w, |c| c.uv), mid(*w, |c| c.uv2)).0)
                });
                let one = scale(sum, 1.0 / places.len() as f32);
                let much = soup.area(f);
                area[soup.of[f]] += much;
                colour[soup.of[f]] = add(colour[soup.of[f]], scale(one, much));
                one
            })
            .collect();
        let main = (0..model.materials.len())
            .filter(|i| model.materials[*i].surface == Surface::Paint && area[*i] > 0.0)
            .max_by(|a, b| area[*a].total_cmp(&area[*b]));
        let mean = |m: usize| scale(colour[m], 1.0 / area[m].max(1e-9));
        let mut s = Self {
            of: Vec::with_capacity(faces.len()),
            paint: main.map(|i| {
                let m = &model.materials[i];
                let [r, g, b] = mean(i);
                SceneMaterial {
                    name: "paint".into(),
                    base_color: [r, g, b, 1.0],
                    metallic: m.metallic * 0.5,
                    roughness: 0.42,
                    clearcoat: m.clearcoat,
                    clearcoat_roughness: m.clearcoat_roughness.max(0.05),
                    surface: "paint",
                    ..SceneMaterial::default()
                }
            }),
            lamps: Vec::new(),
            all: Vec::new(),
        };
        // First what shines, so that its numbers are known. Each kind looks
        // like what there is most of.
        let mut much: Vec<(Shines, usize, f32, usize)> = Vec::new();
        for &f in faces.iter().chain(lamps.iter().flatten()) {
            let i = soup.of[f];
            let Some(kind) = Shines::of(model.materials.get(i)) else { continue };
            match much.iter_mut().find(|m| (m.0, m.1) == (kind, i)) {
                Some(m) => m.2 += soup.area(f),
                None => much.push((kind, i, soup.area(f), f)),
            }
        }
        much.sort_by(|a, b| b.2.total_cmp(&a.2));
        for (kind, i, _, f) in much {
            let m = &model.materials[i];
            if s.lamps.iter().all(|l| l.0 != kind) {
                let c = soup.corners[soup.faces[f][0] as usize];
                let [r, g, b] = colour_of(model, Some(m), c.uv, c.uv2).0;
                let dark = see_through(m);
                let base_color = if dark { [0.010, 0.012, 0.015, 1.0] } else { [r, g, b, 1.0] };
                s.lamps.push((
                    kind,
                    SceneMaterial {
                        name: m.name.clone(),
                        base_color,
                        metallic: 0.0,
                        roughness: if dark { 0.08 } else { 0.3 },
                        lamp: m.lamp.as_ref().map(lamp),
                        ..SceneMaterial::default()
                    },
                ));
            }
        }
        for (k, &f) in faces.iter().enumerate() {
            let i = soup.of[f];
            if let Some(kind) = Shines::of(model.materials.get(i)) {
                let lamp = s.lamps.iter().position(|l| l.0 == kind).unwrap_or(0);
                s.of.push(1 + lamp);
                continue;
            }
            // Faces of the paint that carry another colour, a stripe or a
            // number, keep that.
            let own = seen[k].map(srgb);
            let differs = |a: V3| {
                let a = a.map(srgb);
                (0..3).map(|c| own[c].abs_diff(a[c])).max().unwrap_or(0)
            };
            if Some(i) == main && differs(mean(i)) < 48 {
                s.of.push(0);
                continue;
            }
            let shown = if differs(mean(i)) < 26 { mean(i).map(srgb) } else { own };
            let m = model.materials.get(i);
            let (metal, rough) = m.map_or((0.0, 0.7), |m| {
                let map = m.metal_rough_texture.and_then(|t| model.textures.get(t));
                (m.metallic * if map.is_some() { 0.6 } else { 1.0 }, m.roughness.max(0.12))
            });
            let mut shown = shown;
            let mut shine = [(rough * 255.0) as u8, (metal * 255.0) as u8];
            if m.is_some_and(see_through) {
                (shown, shine) = ([22, 26, 30], [20, 0]);
            }
            // The nearest that is there already, once there are many.
            let far = |a: &([u8; 3], [u8; 2])| {
                let c = (0..3).map(|k| u32::from(a.0[k].abs_diff(shown[k]))).max().unwrap_or(0);
                let r = (0..2).map(|k| u32::from(a.1[k].abs_diff(shine[k]))).max().unwrap_or(0);
                c + r / 4
            };
            let nearest = (0..s.all.len()).min_by_key(|i| far(&s.all[*i]));
            let full = s.all.len() == PALETTE * PALETTE;
            let class = match nearest.filter(|i| full || far(&s.all[*i]) < 18) {
                Some(i) => i,
                None => {
                    s.all.push((shown, shine));
                    s.all.len() - 1
                }
            };
            s.of.push(class + 1 + s.lamps.len());
        }
        s
    }

    /// Which material a class of faces is of, and where its colour lies.
    fn place(&self, class: usize) -> (usize, [f32; 2]) {
        let lamps = self.lamps.len();
        let i = match class {
            0 => return (0, [0.5; 2]),
            _ if class <= lamps => return (1 + class, [0.5; 2]),
            _ => class - 1 - lamps,
        };
        let on = |v: usize| (v as f32 + 0.5) / PALETTE as f32;
        (1, [on(i % PALETTE), on(i / PALETTE)])
    }

    fn material(&self, of: usize, to: &mut Vec<SceneTexture>) -> SceneMaterial {
        if let (0, Some(paint)) = (of, &self.paint) {
            return paint.clone();
        }
        if let Some((_, lamp)) = of.checked_sub(2).and_then(|i| self.lamps.get(i)) {
            return lamp.clone();
        }
        let side = PALETTE as u32;
        let mut picture = |name: &str, of: fn(&Swatch) -> [u8; 3]| {
            let mut rgba = Vec::with_capacity(PALETTE * PALETTE * 4);
            for i in 0..PALETTE * PALETTE {
                let [r, g, b] = self.all.get(i).map_or([128; 3], of);
                rgba.extend([r, g, b, 255]);
            }
            let mut bytes = std::io::Cursor::new(Vec::new());
            if let Some(i) = image::RgbaImage::from_raw(side, side, rgba) {
                let _ = i.write_to(&mut bytes, image::ImageFormat::Png);
            }
            to.push(SceneTexture {
                name: name.into(),
                bytes: bytes.into_inner(),
                mime: "image/png",
            });
            to.len() - 1
        };
        SceneMaterial {
            name: "far".into(),
            base_color: [1.0; 4],
            base_color_texture: Some(picture("colours", |c| c.0)),
            metallic: 1.0,
            roughness: 1.0,
            metal_rough_texture: Some(picture("shine", |c| [255, c.1[0], c.1[1]])),
            ..SceneMaterial::default()
        }
    }
}

// ---- fewer faces ----------------------------------------------------------

/// How far a place is from the planes it lay on, squared and by area.
#[derive(Clone, Copy, Default)]
struct Quadric([f64; 11]);

impl Quadric {
    fn plane(n: [f64; 3], d: f64, much: f64) -> Self {
        let [a, b, c] = n;
        Self(
            [a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d, 1.0]
                .map(|v| v * much),
        )
    }

    fn add(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a += b;
        }
    }

    fn at(&self, [x, y, z]: [f64; 3]) -> f64 {
        let q = &self.0;
        (q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x)
            + (q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y)
            + (q[7] * z * z + 2.0 * q[8] * z)
            + q[9]
    }
}

/// A move of one point onto another.
#[derive(Clone, Copy)]
struct Fold {
    cost: f32,
    /// It is off by less than anybody can tell.
    free: bool,
    from: u32,
    to: u32,
}

struct Net {
    points: Vec<[f64; 3]>,
    corners: Vec<Corner>,
    faces: Vec<[u32; 3]>,
    of: Vec<usize>,
    on: Vec<usize>,
    quadrics: Vec<Quadric>,
}

/// The faces at each point.
struct Ring {
    first: Vec<u32>,
    faces: Vec<u32>,
}

impl Ring {
    fn of(net: &Net) -> Self {
        let mut first = vec![0u32; net.points.len() + 1];
        for c in net.faces.iter().flatten() {
            first[net.point(*c) as usize + 1] += 1;
        }
        for i in 1..first.len() {
            first[i] += first[i - 1];
        }
        let mut next = first.clone();
        let mut faces = vec![0; net.faces.len() * 3];
        for (f, face) in net.faces.iter().enumerate() {
            for c in face {
                let n = &mut next[net.point(*c) as usize];
                faces[*n as usize] = f as u32;
                *n += 1;
            }
        }
        Self { first, faces }
    }

    fn at(&self, point: u32) -> &[u32] {
        let i = point as usize;
        &self.faces[self.first[i] as usize..self.first[i + 1] as usize]
    }
}

fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Net {
    fn of(soup: &Soup, faces: &[usize]) -> Self {
        Self {
            points: soup.points.iter().map(|p| p.map(f64::from)).collect(),
            corners: soup.corners.clone(),
            faces: faces.iter().map(|f| soup.faces[*f]).collect(),
            of: faces.iter().map(|f| soup.of[*f]).collect(),
            on: faces.iter().map(|f| soup.on[*f]).collect(),
            quadrics: Vec::new(),
        }
    }

    /// What is left, to go on from.
    fn soup(&self, from: &Soup) -> Soup {
        Soup {
            points: self.points.iter().map(|p| p.map(|v| v as f32)).collect(),
            corners: self.corners.clone(),
            faces: self.faces.clone(),
            of: self.of.clone(),
            on: self.on.clone(),
            wheels: from.wheels.clone(),
            shows: Vec::new(),
            lo: from.lo,
            hi: from.hi,
        }
    }

    fn point(&self, corner: u32) -> u32 {
        self.corners[corner as usize].point
    }

    fn at(&self, corner: u32) -> [f64; 3] {
        self.points[self.point(corner) as usize]
    }

    /// Each pair of points with a face between them, and how many faces those
    /// are: the first two of them.
    fn edges(&self) -> Vec<(u64, u32)> {
        let mut all: Vec<(u64, u32)> = Vec::with_capacity(self.faces.len() * 3);
        for (f, c) in self.faces.iter().enumerate() {
            let p = c.map(|c| u64::from(self.point(c)));
            for k in 0..3 {
                let (a, b) = (p[k], p[(k + 1) % 3]);
                all.push((a.min(b) << 32 | a.max(b), f as u32));
            }
        }
        all.sort_unstable();
        all
    }

    /// The planes at each point.
    fn measure(&mut self) {
        self.quadrics = vec![Quadric::default(); self.points.len()];
        for c in &self.faces {
            let [a, b, d] = c.map(|c| self.at(c));
            let n = cross64(sub64(b, a), sub64(d, a));
            let twice = dot64(n, n).sqrt();
            if twice > 1e-18 {
                let n = n.map(|v| v / twice);
                let q = Quadric::plane(n, -dot64(n, a), twice * 0.5);
                for c in c {
                    let p = self.corners[*c as usize].point as usize;
                    self.quadrics[p].add(&q);
                }
            }
        }
        // Edges where the surface ends, or its colour changes, stay in place.
        let edges = self.edges();
        for all in edges.chunk_by(|a, b| a.0 == b.0) {
            let f = all[0].1 as usize;
            let ends = all.len() == 1;
            if !ends && !(all.len() == 2 && self.of[f] != self.of[all[1].1 as usize]) {
                continue;
            }
            let (a, b) = ((all[0].0 >> 32) as usize, all[0].0 as u32 as usize);
            let (pa, pb) = (self.points[a], self.points[b]);
            let c = self.faces[f].map(|c| self.at(c));
            let n = cross64(sub64(c[1], c[0]), sub64(c[2], c[0]));
            let along = sub64(pb, pa);
            let wall = cross64(along, n);
            let far = dot64(wall, wall).sqrt();
            if far > 1e-18 {
                let wall = wall.map(|v| v / far);
                let much = dot64(along, along) * if ends { 4.0 } else { 1.5 };
                let q = Quadric::plane(wall, -dot64(wall, pa), much);
                self.quadrics[a].add(&q);
                self.quadrics[b].add(&q);
            }
        }
    }

    /// Takes faces away until `most` are left, and on as long as nothing moves
    /// by more than `off` metres. `plain`: nothing lies on them but one colour
    /// each.
    fn simplify(&mut self, most: usize, off: f64, plain: bool) {
        self.measure();
        let small = off * off * 0.05;
        // Rather some faces more than a part that is missing.
        let limit = off * off * 4.0;
        // What is smooth shall stay so: a normal that is turned by twenty
        // degrees is as bad as a place that is off by almost a pixel.
        // From far away it has no such normals; there no colour may spread.
        let bend = off * off * if plain { 3.0 } else { 12.0 };
        let held = self.thin(off, most);
        // In each round the cheapest moves that do not touch each other.
        for _ in 0..90 {
            let left = self.faces.len();
            if left <= 12 {
                break;
            }
            let ring = Ring::of(self);
            let mut pairs: Vec<u64> = self.edges().into_iter().map(|e| e.0).collect();
            pairs.dedup();
            let over = left.saturating_sub(most);
            let mut folds = self.weigh(&pairs, &ring, [small, limit, bend], plain, &held);
            folds.retain(|f| f.free || (over > 0 && f.cost.is_finite()));
            folds.sort_unstable_by(|a, b| {
                a.cost.total_cmp(&b.cost).then((a.from, a.to).cmp(&(b.from, b.to)))
            });
            // Not far beyond what is needed: later rounds find cheaper ones.
            let wanted = (over / 2 + 1).min(pairs.len() / 10 + 1);
            let dearest = folds.get(wanted).map_or(f32::MAX, |f| f.cost);
            let mut locked = vec![false; self.points.len()];
            let mut dead = vec![false; left];
            let (mut gone, mut moves) = (0, 0);
            for f in &folds {
                if !f.free && (gone >= over || (f.cost > dearest && moves > 0)) {
                    continue;
                }
                let (a, b) = (f.from, f.to);
                if locked[a as usize] || locked[b as usize] || self.turns_over(a, b, &ring) {
                    continue;
                }
                for p in [a, b] {
                    for face in ring.at(p) {
                        for c in self.faces[*face as usize] {
                            locked[self.point(c) as usize] = true;
                        }
                    }
                }
                gone += self.merge(a, b, &ring, &mut dead);
                moves += 1;
            }
            if moves == 0 {
                break;
            }
            let mut i = 0;
            self.faces.retain(|_| {
                i += 1;
                !dead[i - 1]
            });
            for list in [&mut self.of, &mut self.on] {
                let mut i = 0;
                list.retain(|_| {
                    i += 1;
                    !dead[i - 1]
                });
            }
        }
    }

    /// Posts, pipes and rails: long, and just thick enough to be seen where
    /// `off` is a pixel. For each point the square of how far it may move
    /// (infinite for all else), so that they do not fall flat and vanish.
    fn thin(&self, off: f64, most: usize) -> Vec<f64> {
        let n = self.points.len();
        let mut up: Vec<u32> = (0..n as u32).collect();
        let top = |up: &mut [u32], mut i: u32| {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        };
        for f in &self.faces {
            let [a, b, c] = f.map(|c| self.point(c));
            let a = top(&mut up, a);
            for other in [b, c] {
                let o = top(&mut up, other);
                up[o as usize] = a;
            }
        }
        // Of each piece the box around it, its surface and its volume.
        #[derive(Clone)]
        struct Piece {
            lo: [f64; 3],
            hi: [f64; 3],
            area: f64,
            volume: f64,
        }
        let none = Piece { lo: [f64::MAX; 3], hi: [f64::MIN; 3], area: 0.0, volume: 0.0 };
        let mut all: HashMap<u32, Piece> = HashMap::new();
        for (i, p) in self.points.iter().enumerate() {
            let piece = all.entry(top(&mut up, i as u32)).or_insert_with(|| none.clone());
            for k in 0..3 {
                piece.lo[k] = piece.lo[k].min(p[k]);
                piece.hi[k] = piece.hi[k].max(p[k]);
            }
        }
        for f in &self.faces {
            let Some(piece) = all.get_mut(&top(&mut up, self.point(f[0]))) else { continue };
            let middle = [0, 1, 2].map(|k| (piece.lo[k] + piece.hi[k]) * 0.5);
            let [a, b, c] = f.map(|c| sub64(self.at(c), middle));
            let n = cross64(sub64(b, a), sub64(c, a));
            piece.area += dot64(n, n).sqrt() * 0.5;
            piece.volume += dot64(a, n) / 6.0;
        }
        let long = |p: &Piece| {
            let d = sub64(p.hi, p.lo);
            dot64(d, d).sqrt()
        };
        let mut thin: Vec<(u32, f64, f64)> = all
            .iter()
            .filter_map(|(k, p)| {
                let radius = 2.0 * p.volume.abs() / p.area.max(1e-12);
                let shows = radius > 1e-4 && radius > off * 0.17 && radius < off * 3.0;
                (shows && long(p) > off * 6.0).then(|| (*k, long(p), radius))
            })
            .collect();
        // Not so many that nothing is left for the rest.
        thin.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        thin.truncate(most / 60);
        let held: HashMap<u32, f64> =
            thin.into_iter().map(|(k, _, r)| (k, (r * 0.45).powi(2) * 0.2)).collect();
        (0..n as u32).map(|i| *held.get(&top(&mut up, i)).unwrap_or(&f64::INFINITY)).collect()
    }

    /// What each edge would cost, folded its cheaper way.
    fn weigh(
        &self,
        pairs: &[u64],
        ring: &Ring,
        [small, limit, bend]: [f64; 3],
        plain: bool,
        held: &[f64],
    ) -> Vec<Fold> {
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 5));
        let part = pairs.len().div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            let jobs: Vec<_> = pairs
                .chunks(part)
                .map(|pairs| {
                    scope.spawn(move || {
                        let mut out = Vec::with_capacity(pairs.len());
                        for pair in pairs {
                            let (a, b) = ((pair >> 32) as u32, *pair as u32);
                            let cost = |from, to| self.cost(from, to, ring, plain, bend);
                            let (one, two) = (cost(a, b), cost(b, a));
                            let (cost, from, to) =
                                if one <= two { (one, a, b) } else { (two, b, a) };
                            let much =
                                self.quadrics[a as usize].0[10] + self.quadrics[b as usize].0[10];
                            let free =
                                cost <= small.min(held[a as usize].min(held[b as usize])) * much;
                            // What is thin may not fall flat.
                            let most = held[a as usize].min(held[b as usize]).min(limit);
                            let cost = if cost > most * much { f64::INFINITY } else { cost };
                            out.push(Fold { cost: cost as f32, free, from, to });
                        }
                        out
                    })
                })
                .collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).flatten().collect()
        })
    }

    fn cost(&self, from: u32, to: u32, ring: &Ring, plain: bool, bend: f64) -> f64 {
        let (a, b) = (from as usize, to as usize);
        let at = self.points[b];
        let along = sub64(at, self.points[a]);
        let far = dot64(along, along);
        let mut cost = self.quadrics[a].at(at).max(0.0) + self.quadrics[b].at(at).max(0.0);
        // A blade that falls together leaves nothing, though none of it comes
        // out of its plane: what is lost counts by how far it goes.
        let mut lost = 0.0;
        // And how much of each colour there is more than before.
        let mut more = [(usize::MAX, 0.0); 4];
        for &f in ring.at(from) {
            let c = self.faces[f as usize];
            let area = |[p, q, r]: [[f64; 3]; 3]| {
                let n = cross64(sub64(q, p), sub64(r, p));
                dot64(n, n).sqrt() * 0.5
            };
            let mut less = area(c.map(|c| self.at(c)));
            if !c.iter().any(|c| self.point(*c) == to) {
                less -= area(c.map(|c| if self.point(c) == from { at } else { self.at(c) }));
            }
            lost += less;
            let of = self.of[f as usize];
            if let Some(m) = more.iter_mut().find(|m| m.0 == of || m.0 == usize::MAX) {
                *m = (of, m.1 - less);
            }
        }
        cost += lost.max(0.0) * far * 0.5;
        if plain {
            cost += more.iter().map(|m| m.1.max(0.0)).sum::<f64>() * bend;
        }
        if !plain {
            // What lies on faces that find no corner of theirs there is
            // pulled along.
            let mates = self.mates(from, to, ring);
            for &f in ring.at(from) {
                let c = self.faces[f as usize];
                if c.iter().any(|c| self.point(*c) == to) {
                    continue;
                }
                let Some(own) = c.into_iter().find(|c| self.point(*c) == from) else { continue };
                let [p, q, r] = c.map(|c| self.at(c));
                let n = cross64(sub64(q, p), sub64(r, p));
                let area = dot64(n, n).sqrt() * 0.5;
                cost += area
                    * match mates.iter().find(|m| m.0 == own) {
                        Some((_, mate)) => {
                            let n = [own, *mate].map(|c| self.corners[c as usize].normal);
                            bend * f64::from(1.0 - dot(n[0], n[1])).max(0.0)
                        }
                        None => far * 0.25,
                    };
            }
        }
        // Where all else is equal the shortest goes first.
        cost + far * far * 1e-7
    }

    /// The corners at `to` that go on from those at `from`, along the faces
    /// that have both.
    fn mates(&self, from: u32, to: u32, ring: &Ring) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        for &f in ring.at(from) {
            let c = self.faces[f as usize];
            let find = |p: u32| c.into_iter().find(|c| self.point(*c) == p);
            if let (Some(a), Some(b)) = (find(from), find(to))
                && !out.iter().any(|m| m.0 == a)
            {
                out.push((a, b));
            }
        }
        out
    }

    /// Some face would look the other way.
    fn turns_over(&self, from: u32, to: u32, ring: &Ring) -> bool {
        let at = self.points[to as usize];
        ring.at(from).iter().any(|&f| {
            let c = self.faces[f as usize];
            if c.iter().any(|c| self.point(*c) == to) {
                return false;
            }
            let old = c.map(|c| self.at(c));
            let new = c.map(|c| if self.point(c) == from { at } else { self.at(c) });
            let n = |p: [[f64; 3]; 3]| cross64(sub64(p[1], p[0]), sub64(p[2], p[0]));
            let (a, b) = (n(old), n(new));
            let (la, lb) = (dot64(a, a).sqrt(), dot64(b, b).sqrt());
            lb < 1e-14 || dot64(a, b) < 0.2 * la * lb
        })
    }

    /// Moves a point onto another; so many faces are gone then.
    fn merge(&mut self, from: u32, to: u32, ring: &Ring, dead: &mut [bool]) -> usize {
        let mut mates = self.mates(from, to, ring);
        let mut gone = 0;
        for &f in ring.at(from) {
            let c = self.faces[f as usize];
            if c.iter().any(|c| self.point(*c) == to) {
                gone += usize::from(!dead[f as usize]);
                dead[f as usize] = true;
                continue;
            }
            for k in 0..3 {
                if self.point(c[k]) != from {
                    continue;
                }
                let known = mates.iter().find(|m| m.0 == c[k]).map(|m| m.1);
                let mate = known.unwrap_or_else(|| {
                    self.corners.push(Corner { point: to, ..self.corners[c[k] as usize] });
                    let mate = self.corners.len() as u32 - 1;
                    mates.push((c[k], mate));
                    mate
                });
                self.faces[f as usize][k] = mate;
            }
        }
        let q = self.quadrics[from as usize];
        self.quadrics[to as usize].add(&q);
        gone
    }

    /// New normals for each corner of each face: smooth but for sharp edges.
    fn normals(&self) -> Vec<[V3; 3]> {
        let own: Vec<V3> = self
            .faces
            .iter()
            .map(|c| {
                let [a, b, d] = c.map(|c| self.at(c));
                cross64(sub64(b, a), sub64(d, a)).map(|v| v as f32)
            })
            .collect();
        let mut around: Vec<Vec<u32>> = vec![Vec::new(); self.points.len()];
        for (f, c) in self.faces.iter().enumerate() {
            for c in c {
                around[self.point(*c) as usize].push(f as u32);
            }
        }
        (0..self.faces.len())
            .map(|f| {
                let me = unit(own[f]);
                self.faces[f].map(|c| {
                    let sum = around[self.point(c) as usize]
                        .iter()
                        .map(|o| own[*o as usize])
                        .filter(|n| dot(unit(*n), me) > 0.75)
                        .fold([0.0; 3], add);
                    unit(sum)
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mesh;

    /// A ball of so many rings, with a smaller one inside.
    fn ball(rings: usize, radius: f32, material: usize) -> Mesh {
        let mut m = Mesh { material: Some(material), ..Mesh::default() };
        let round = rings * 2;
        for y in 0..=rings {
            for x in 0..=round {
                let (a, b) = (
                    y as f32 / rings as f32 * std::f32::consts::PI,
                    x as f32 / round as f32 * std::f32::consts::TAU,
                );
                let n = [a.sin() * b.sin(), a.cos(), a.sin() * b.cos()];
                m.positions.push(scale(n, radius));
                m.normals.push(n);
                m.uvs.push([x as f32 / round as f32, y as f32 / rings as f32]);
            }
        }
        for y in 0..rings {
            for x in 0..round {
                let at = |x: usize, y: usize| (y * (round + 1) + x) as u32;
                let [a, b, c, d] = [at(x, y), at(x, y + 1), at(x + 1, y + 1), at(x + 1, y)];
                m.indices.extend([a, b, c, a, c, d]);
            }
        }
        m
    }

    fn read_back(bytes: &[u8]) -> Model {
        let path = std::env::temp_dir().join(format!(
            "far-{}-{:p}.glb",
            std::process::id(),
            bytes.as_ptr()
        ));
        std::fs::write(&path, bytes).unwrap();
        let model = crate::read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        model
    }

    #[test]
    fn faces_go_where_nobody_can_tell() {
        let paint = Material { surface: Surface::Paint, ..Material::default() };
        let red = Material { base_color: [0.8, 0.02, 0.02, 1.0], ..Material::default() };
        let mut model = Model {
            meshes: vec![ball(90, 1.0, 0), ball(20, 0.5, 1)],
            materials: vec![paint, red],
            ..Model::default()
        };
        model.finish(0);
        for (step, bytes) in versions(&mut model).unwrap().iter().enumerate() {
            let far = read_back(bytes);
            assert_eq!(far.warnings, Vec::<String>::new());
            assert_eq!(far.materials.len(), 1, "only the outer ball shows");
            let n = far.stats.triangles;
            assert!(n <= TRIANGLES[step] && n < model.stats.triangles && n > 40, "{step}: {n}");
            let pixel = 3f32.sqrt() / UNTIL[step];
            for mesh in &far.meshes {
                for t in mesh.indices.as_chunks::<3>().0 {
                    let p = t.map(|i| mesh.positions[i as usize]);
                    let mid = scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0);
                    let off = 1.0 - dot(mid, mid).sqrt();
                    assert!(off.abs() < pixel * 2.0, "{step}: {off}, a pixel is {pixel}");
                }
            }
        }
    }

    #[test]
    fn near_by_one_looks_through_the_panes_and_wheels_can_turn() {
        let glass = Material { transmission: 0.9, base_color: [1.0; 4], ..Material::default() };
        let red = Material { base_color: [0.8, 0.02, 0.02, 1.0], ..Material::default() };
        let mut wheel = ball(20, 0.3, 1);
        for p in &mut wheel.positions {
            *p = add(*p, [2.0, 0.3, 0.0]);
        }
        wheel.node = Some(0);
        let mut rest = [[0.0; 4]; 4];
        (0..4).for_each(|i| rest[i][i] = 1.0);
        let root = rest;
        rest[3] = [2.0, 0.3, 0.0, 1.0];
        let bone = crate::Bone {
            name: "wheel_fl".into(),
            parent: None,
            rest,
            inherit: true,
            joint: false,
        };
        let mut model = Model {
            meshes: vec![ball(30, 1.0, 0), ball(20, 0.5, 1), wheel],
            materials: vec![glass, red],
            bones: vec![bone],
            root,
            ..Model::default()
        };
        model.finish(0);
        let all = versions(&mut model).unwrap();
        let near = read_back(&all[0]);
        assert!(near.materials.iter().any(|m| m.transmission > 0.8));
        let inside = |m: &Mesh| m.positions.iter().any(|p| dot(*p, *p) < 0.3);
        assert!(near.meshes.iter().any(inside));
        for bytes in &all[..2] {
            let far = read_back(bytes);
            let on_wheel = |m: &&Mesh| m.node.is_some_and(|n| far.bones[n].name == "wheel_fl");
            let turns = far.meshes.iter().find(on_wheel).unwrap();
            let mid = turns.positions.iter().fold([0.0; 3], |a, p| add(a, *p));
            let mid = scale(mid, 1.0 / turns.positions.len() as f32);
            assert!((mid[0] - 2.0).abs() < 0.05 && (mid[1] - 0.3).abs() < 0.05, "{mid:?}");
        }
        let far = read_back(&all[1]);
        assert!(far.materials.iter().all(|m| m.transmission == 0.0));
        assert!(!far.meshes.iter().any(inside), "behind a dark pane there is nothing");
    }

    /// A box between two corners.
    fn block(lo: V3, hi: V3, material: usize) -> Mesh {
        let mut mesh = Mesh { material: Some(material), ..Mesh::default() };
        for k in 0..3 {
            for (side, at) in [(-1.0, lo), (1.0, hi)] {
                let first = mesh.positions.len() as u32;
                let mut normal = [0.0; 3];
                normal[k] = side;
                for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    let mut p = at;
                    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
                    p[u] = [lo[u], hi[u]][a];
                    p[v] = [lo[v], hi[v]][b];
                    mesh.positions.push(p);
                    mesh.normals.push(normal);
                    mesh.uvs.push([a as f32, b as f32]);
                }
                let turn = if side > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
                mesh.indices.extend(turn.map(|i| first + i));
            }
        }
        mesh
    }

    #[test]
    fn some_windows_of_a_house_are_lit_at_night_and_a_window_is_lit_as_a_whole() {
        let wall = Material {
            name: "wall".into(),
            base_color: [0.6, 0.5, 0.4, 1.0],
            ..Material::default()
        };
        let glass = Material { transmission: 0.9, base_color: [1.0; 4], ..Material::default() };
        let mut meshes = vec![block([0.0; 3], [20.0, 9.0, 8.0], 0)];
        for (floor, i) in (0..3).flat_map(|f| (0..7).map(move |i| (f, i))) {
            let (x, y) = (1.0 + i as f32 * 2.6, 1.0 + floor as f32 * 2.9);
            // Two panes with a bar between them.
            for a in [0.0, 0.62] {
                meshes.push(block([x + a, y, 8.0], [x + a + 0.55, y + 1.3, 8.05], 1));
            }
        }
        let mut model = Model { meshes, materials: vec![wall, glass], ..Model::default() };
        model.finish(0);
        for (step, bytes) in versions(&mut model).unwrap().iter().enumerate() {
            let far = read_back(bytes);
            let mut lots: HashMap<usize, Vec<V3>> = HashMap::new();
            for mesh in &far.meshes {
                let m = &far.materials[mesh.material.unwrap()];
                let Some(lot) = LOTS.iter().position(|n| *n == m.name) else { continue };
                assert_eq!(m.lamp.unwrap().gives(LampFunction::Day), Some(ROOM));
                lots.entry(lot).or_default().extend(&mesh.positions);
            }
            let names: Vec<_> = far.materials.iter().map(|m| m.name.as_str()).collect();
            assert_eq!(lots.len(), 3, "{step}: some are of each lot: {names:?}");
            // Both panes of a window are of the same.
            for (floor, i) in (0..3).flat_map(|f| (0..7).map(move |i| (f, i))) {
                let (x, y) = (1.0 + i as f32 * 2.6, 1.0 + floor as f32 * 2.9);
                let on =
                    |p: &V3| p[0] > x - 0.1 && p[0] < x + 1.3 && p[1] > y - 0.1 && p[1] < y + 1.4;
                let of = lots.values().filter(|all| all.iter().any(on)).count();
                assert_eq!(of, 1, "{step}: floor {floor}, window {i}");
            }
        }
    }

    #[test]
    fn lamps_shine_from_far_away() {
        let light = |f, rgb| Some(crate::Lamp::default().with(f, rgb));
        let paint = Material { surface: Surface::Paint, ..Material::default() };
        let front = Material { lamp: light(LampFunction::Beam, [9.0; 3]), ..Material::default() };
        let rear =
            Material { lamp: light(LampFunction::Tail, [2.0, 0.0, 0.0]), ..Material::default() };
        let mut model = Model {
            meshes: vec![
                block([-0.9, 0.2, -2.2], [0.9, 1.4, 2.2], 0),
                block([0.5, 0.6, 2.2], [0.8, 0.75, 2.25], 1),
                block([0.5, 0.6, -2.25], [0.8, 0.75, -2.2], 2),
            ],
            materials: vec![paint, front, rear],
            ..Model::default()
        };
        model.finish(0);
        let far = read_back(&versions(&mut model).unwrap()[STEPS - 1]);
        for (f, ahead) in [(LampFunction::Beam, 1.0), (LampFunction::Tail, -1.0)] {
            let lamp = |m: &&Mesh| {
                far.materials[m.material.unwrap()].lamp.is_some_and(|l| l.gives(f).is_some())
            };
            let mesh = far.meshes.iter().find(lamp).expect("it is there");
            assert!(mesh.positions.iter().all(|p| p[2] * ahead > 2.1));
        }
    }

    #[test]
    fn a_street_lamp_shines_down_through_its_lens_from_far_away() {
        let glass = Material { transmission: 0.9, base_color: [1.0; 4], ..Material::default() };
        let light = Some(crate::Lamp::default().with(LampFunction::Day, [1.5, 1.1, 0.7]));
        let post = [
            block([-0.06, 0.0, -0.06], [0.06, 8.05, 0.06], 0),
            block([-0.15, 8.05, 0.0], [0.15, 8.2, 1.0], 0),
            block([-0.15, 7.98, 0.0], [-0.13, 8.05, 1.0], 0),
            block([0.13, 7.98, 0.0], [0.15, 8.05, 1.0], 0),
            block([-0.13, 7.98, 0.0], [0.13, 8.05, 0.02], 0),
            block([-0.13, 7.98, 0.98], [0.13, 8.05, 1.0], 0),
            block([-0.13, 7.99, 0.02], [0.13, 8.0, 0.98], 1),
        ];
        // One lamp, or many small ones side by side.
        let one = vec![block([-0.08, 8.02, 0.2], [0.08, 8.045, 0.8], 2)];
        let small = |i: i32| {
            let (x, z) = ((i % 5 - 2) as f32 * 0.035, 0.2 + (i / 5) as f32 * 0.035);
            block([x - 0.006, 8.03, z], [x + 0.006, 8.045, z + 0.012], 2)
        };
        // They may lie right behind the lens as well.
        let low = |mut m: Mesh| {
            m.positions.iter_mut().for_each(|p| p[1] -= 0.026);
            m
        };
        let many: Vec<Mesh> = (0..80).map(small).collect();
        for lamps in [one, many.clone(), many.into_iter().map(low).collect()] {
            let mut model = Model {
                meshes: post.iter().cloned().chain(lamps).collect(),
                materials: vec![
                    Material::default(),
                    glass.clone(),
                    Material { lamp: light, ..Material::default() },
                ],
                ..Model::default()
            };
            model.finish(0);
            for file in &versions(&mut model).unwrap()[1..] {
                let far = read_back(file);
                let lamp = |m: &&Mesh| far.materials[m.material.unwrap()].lamp.is_some();
                let mesh = far.meshes.iter().find(lamp).expect("it is there");
                let looks = |y: f32| mesh.normals.iter().any(|n| n[1] * y > 0.9);
                assert!(looks(-1.0) && !looks(1.0), "{:?}", mesh.normals);
                // From below nothing lies before it.
                let (from, up) = ([0.02, 5.0, 0.5], [0.0, 1.0, 0.0]);
                let hit = |m: &Mesh| -> f32 {
                    let faces = m.indices.as_chunks::<3>().0.iter();
                    let far = faces.filter_map(|f| {
                        let [a, b, c] = f.map(|c| m.positions[c as usize]);
                        let n = cross(sub(b, a), sub(c, a));
                        let deep = dot(sub(a, from), n) / dot(up, n);
                        let at = add(from, scale(up, deep));
                        let inside = [(a, b), (b, c), (c, a)]
                            .into_iter()
                            .all(|(a, b)| dot(cross(sub(b, a), sub(at, a)), n) >= 0.0);
                        (deep.is_finite() && deep > 0.0 && inside).then_some(deep)
                    });
                    far.fold(f32::MAX, f32::min)
                };
                let first = far.meshes.iter().min_by(|a, b| hit(a).total_cmp(&hit(b))).unwrap();
                assert!(lamp(&first) && hit(first) < 4.0, "{:?}", first.positions);
            }
        }
    }

    #[test]
    fn a_post_stays_when_all_else_gets_plain() {
        let mut post = Mesh { material: Some(0), ..Mesh::default() };
        for i in 0..=40u32 {
            for k in 0..16u32 {
                let (s, c) = (k as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
                post.positions.push([s * 0.05, i as f32 * 0.2, c * 0.05]);
                post.normals.push([s, 0.0, c]);
                post.uvs.push([k as f32 / 16.0, i as f32 / 40.0]);
                if i < 40 {
                    let (a, b) = (i * 16 + k, i * 16 + (k + 1) % 16);
                    post.indices.extend([a, b, b + 16, a, b + 16, a + 16]);
                }
            }
        }
        let meshes = vec![post, block([-0.1, 7.9, -0.1], [0.1, 8.1, 0.6], 0)];
        let materials = vec![Material::default()];
        let mut model = Model { meshes, materials, ..Model::default() };
        model.finish(0);
        for file in versions(&mut model).unwrap() {
            let far = read_back(&file);
            let low = |m: &Mesh| m.positions.iter().map(|p| p[1]).fold(9.0, f32::min);
            assert!(far.meshes.iter().map(low).fold(9.0, f32::min) < 0.3);
            assert!(far.stats.triangles < 700, "{}", far.stats.triangles);
        }
    }

    #[test]
    fn colours_stay_where_they_are_and_plants_become_boards() {
        // The lower half green, the upper white.
        let half =
            Texture { width: 1, height: 2, rgba: vec![250, 250, 250, 255, 20, 200, 30, 255] };
        let painted =
            Material { base_color_texture: Some(0), base_color: [1.0; 4], ..Material::default() };
        let mut model = Model {
            meshes: vec![ball(60, 1.0, 0)],
            materials: vec![painted.clone()],
            textures: vec![half],
            ..Model::default()
        };
        model.finish(0);
        let all = versions(&mut model).unwrap();
        let mut far = read_back(&all[STEPS - 1]);
        far.decode_textures();
        let picture = &far.textures[far.materials[0].base_color_texture.unwrap()];
        let mut wrong = 0;
        for t in far.meshes[0].indices.as_chunks::<3>().0 {
            let y = t.iter().map(|i| far.meshes[0].positions[*i as usize][1]).sum::<f32>() / 3.0;
            let [r, _, _, _] = texel(picture, far.meshes[0].uvs[t[0] as usize]);
            wrong += usize::from((y > 0.1 && r < 180) || (y < -0.1 && r > 80));
        }
        assert_eq!(wrong, 0);
        // Leaves: the same ball cut out by a picture.
        model.materials[0].cutoff = 0.5;
        let far = read_back(&versions(&mut model).unwrap()[STEPS - 1]);
        assert_eq!(far.stats.triangles, 6);
        assert!(far.materials[0].cutoff > 0.0);
    }

    #[test]
    fn the_files_stand_beside_the_model() {
        assert_eq!(beside("assets/oak.glb", 2), "assets/oak.far2.glb");
    }
}
