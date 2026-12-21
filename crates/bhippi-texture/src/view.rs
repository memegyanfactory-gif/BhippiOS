//! The Model editor's view of a mesh, drawn on the CPU fast enough to turn
//! with the hand: a camera (perspective or flat), the geometry kept ready
//! between pictures, and a raster that works in strips on several threads.
//! Each pixel knows its face and depth, so picking is exact and "only what
//! is seen" can be told from "through the model".
//!
//! The geometry is built once per mesh; a drag moves its points with a
//! [`Deform`] without running a command. Nothing is kept per picture except
//! the picture itself.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bhippi_geom::{HalfEdgeId, Mesh};

use crate::layers::{Channel, TextureSet};
use crate::math::{V2, V3, add, cross, dot, len, normalize, scale, sub};
use crate::preview::{shade, to_display, to_linear};
use crate::surface::{face_points, surface, triangulate};
use crate::uv::UvMap;

pub const NO_FACE: u32 = u32::MAX;
/// Edges whose faces turn more than this are drawn hard.
const SMOOTH: f32 = 40.0;
/// Rows of a strip, in pixels of the finished picture.
const STRIP: usize = 24;

// ----- the camera -----

/// Where a picture is seen from. `back` points from the scene to the eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: V3,
    pub right: V3,
    pub up: V3,
    pub back: V3,
    /// Perspective: the tangent of half the height's angle. Flat: half the
    /// height in metres.
    pub half: f32,
    pub flat: bool,
    /// The picture's size in pixels.
    pub size: [f32; 2],
}

impl Camera {
    fn near(&self) -> f32 {
        1e-3
    }
    /// Pixels per metre at a metre away (flat: anywhere).
    fn zoom(&self) -> f32 {
        self.size[1] * 0.5 / self.half
    }
    /// How far in front of the eye a point is.
    pub fn distance(&self, p: V3) -> f32 {
        -dot(sub(p, self.eye), self.back)
    }
    /// Where a point is in the picture, and its depth: larger is nearer,
    /// and even along straight lines. `None` behind the eye.
    pub fn project(&self, p: V3) -> Option<[f32; 3]> {
        let d = sub(p, self.eye);
        let z = -dot(d, self.back);
        let (x, y) = (dot(d, self.right), dot(d, self.up));
        let (k, depth) = if self.flat {
            (self.zoom(), -z)
        } else if z > self.near() {
            (self.zoom() / z, 1.0 / z)
        } else {
            return None;
        };
        Some([self.size[0] * 0.5 + x * k, self.size[1] * 0.5 - y * k, depth])
    }
    /// The line of sight through a place in the picture.
    pub fn ray(&self, x: f32, y: f32) -> (V3, V3) {
        let k = self.half / (self.size[1] * 0.5);
        let (x, y) = ((x - self.size[0] * 0.5) * k, (self.size[1] * 0.5 - y) * k);
        let side = add(scale(self.right, x), scale(self.up, y));
        if self.flat {
            (add(self.eye, side), scale(self.back, -1.0))
        } else {
            (self.eye, normalize(sub(side, self.back)))
        }
    }
    /// Metres one pixel covers at a point.
    pub fn pixel(&self, p: V3) -> f32 {
        let z = if self.flat { 1.0 } else { self.distance(p).max(self.near()) };
        z / self.zoom()
    }
}

// ----- the geometry -----

#[derive(Clone, Copy)]
struct Tri {
    v: [u32; 3],
    /// Which shared normal each corner has.
    n: [u32; 3],
    face: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeLine {
    pub id: u32,
    pub a: u32,
    pub b: u32,
    pub border: bool,
}

/// The points as they are drawn: the mesh's, or moved by a drag.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    /// By vertex id; those of removed vertices are not used.
    pub pos: Vec<V3>,
    normals: Vec<V3>,
}

/// A drag: these vertices, taken through `to` (three rows of a matrix).
/// With `weights` (one per vertex, soft selection) each goes that share
/// of the way.
#[derive(Clone, Debug)]
pub struct Deform {
    pub vertices: Arc<Vec<u32>>,
    pub to: [[f32; 4]; 3],
    pub weights: Option<Arc<Vec<f32>>>,
}

impl Deform {
    pub fn apply(&self, p: V3) -> V3 {
        self.to.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }

    /// The `i`th vertex's point `p`, moved by its share.
    pub fn apply_at(&self, i: usize, p: V3) -> V3 {
        let q = self.apply(p);
        match self.weights.as_ref().and_then(|w| w.get(i)) {
            Some(&w) => [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * w),
            None => q,
        }
    }
}

/// UVs and tangents, for a mesh with a material.
struct Skin {
    uv: Vec<[V2; 3]>,
    tangent: Vec<[[f32; 4]; 3]>,
}

/// A mesh ready to draw.
pub struct Geometry {
    tris: Vec<Tri>,
    pub edges: Vec<EdgeLine>,
    /// Live vertex ids.
    pub vertices: Vec<u32>,
    /// Faces' corners one after another: vertex and shared normal.
    corners: Vec<(u32, u32)>,
    /// Where each face's corners end, and its id.
    ends: Vec<(u32, u32)>,
    slots: [usize; 3],
    skin: Option<Skin>,
    pub rest: Arc<Shape>,
    pub lo: V3,
    pub hi: V3,
}

impl Geometry {
    /// Whether it was made with UVs, so a material can be drawn on it.
    pub fn painted(&self) -> bool {
        self.skin.is_some()
    }

    /// `uv` when a material is shown with it.
    pub fn new(mesh: &Mesh, uv: Option<&UvMap>) -> Self {
        let mut face_n = vec![[0.0f32; 3]; mesh.face_slots()];
        for f in mesh.faces() {
            let n = mesh.face_area_normal(f).map(|c| c as f32);
            face_n[f.index()] = normalize(n);
        }
        // Corners that share a normal: joined across every soft edge.
        let halves = mesh.edge_slots() * 2;
        let mut root: Vec<u32> = (0..halves as u32).collect();
        fn find(root: &mut [u32], mut i: u32) -> u32 {
            while root[i as usize] != i {
                root[i as usize] = root[root[i as usize] as usize];
                i = root[i as usize];
            }
            i
        }
        let limit = SMOOTH.to_radians().cos() - 1e-5;
        let mut edges = Vec::with_capacity(mesh.edge_count());
        for e in mesh.edges() {
            let (a, b) = mesh.edge_vertices(e);
            let (h0, h1) = (e.half(0), e.half(1));
            let sides = (mesh.face(h0), mesh.face(h1));
            edges.push(EdgeLine {
                id: e.0,
                a: a.0,
                b: b.0,
                border: sides.0.is_none() || sides.1.is_none(),
            });
            if let (Some(f), Some(g)) = sides
                && dot(face_n[f.index()], face_n[g.index()]) >= limit
                && !mesh.marks.sharp(e)
            {
                for (x, y) in [(h0, mesh.next(h1)), (h1, mesh.next(h0))] {
                    let (x, y) = (find(&mut root, x.0), find(&mut root, y.0));
                    root[x as usize] = y;
                }
            }
        }
        let mut number = vec![u32::MAX; halves];
        let mut groups = 0;
        let mut corners = Vec::with_capacity(halves);
        let mut ends = Vec::with_capacity(mesh.face_count());
        let mut tris = Vec::with_capacity(mesh.face_count() * 2);
        let wanted = |f: bhippi_geom::FaceId, n: usize| {
            uv.is_none_or(|m| matches!(m.corners.get(f.index()), Some(Some(c)) if c.len() == n))
        };
        for f in mesh.faces() {
            let from = corners.len();
            for h in mesh.face_halfedges(f) {
                let h: HalfEdgeId = h;
                let r = find(&mut root, h.0) as usize;
                if number[r] == u32::MAX {
                    number[r] = groups;
                    groups += 1;
                }
                corners.push((mesh.from(h).0, number[r]));
            }
            let ring = &corners[from..];
            if wanted(f, ring.len()) {
                let p = face_points(mesh, f);
                for t in triangulate(&p) {
                    tris.push(Tri { v: t.map(|k| ring[k].0), n: t.map(|k| ring[k].1), face: f.0 });
                }
            }
            ends.push((corners.len() as u32, f.0));
        }
        let skin = uv.map(|uv| {
            let all = surface(mesh, Some(uv), SMOOTH);
            debug_assert_eq!(all.len(), tris.len());
            Skin {
                uv: all.iter().map(|t| t.uv).collect(),
                tangent: all.iter().map(|t| t.tangent).collect(),
            }
        });
        let mut pos = vec![[0.0; 3]; mesh.vertex_slots()];
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let vertices: Vec<u32> = mesh.vertices().map(|v| v.0).collect();
        for v in mesh.vertices() {
            let p = mesh.position(v).unwrap_or_default();
            pos[v.index()] = p;
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
            }
        }
        if vertices.is_empty() {
            (lo, hi) = ([0.0; 3], [0.0; 3]);
        }
        let mut out = Self {
            tris,
            edges,
            vertices,
            corners,
            ends,
            slots: [mesh.vertex_slots(), mesh.edge_slots(), mesh.face_slots()],
            skin,
            rest: Arc::default(),
            lo,
            hi,
        };
        let mut rest = Shape { pos, normals: vec![[0.0; 3]; groups as usize] };
        out.smooth(&mut rest);
        out.rest = Arc::new(rest);
        out
    }

    /// Ids ever given to vertices, edges and faces: how long [`Marks`] are.
    pub fn slots(&self) -> [usize; 3] {
        self.slots
    }
    pub fn faces(&self) -> impl Iterator<Item = (u32, impl Iterator<Item = u32> + '_)> + '_ {
        let mut from = 0;
        self.ends.iter().map(move |&(end, id)| {
            let ring = &self.corners[from as usize..end as usize];
            from = end;
            (id, ring.iter().map(|c| c.0))
        })
    }
    pub fn triangles(&self) -> usize {
        self.tris.len()
    }
    pub fn textured(&self) -> bool {
        self.skin.is_some()
    }

    fn smooth(&self, shape: &mut Shape) {
        shape.normals.iter_mut().for_each(|n| *n = [0.0; 3]);
        let mut from = 0;
        for &(end, _) in &self.ends {
            let ring = &self.corners[from as usize..end as usize];
            from = end;
            let o = shape.pos[ring[0].0 as usize];
            let mut n = [0.0; 3];
            for w in ring.windows(2).skip(1) {
                let (a, b) = (shape.pos[w[0].0 as usize], shape.pos[w[1].0 as usize]);
                n = add(n, cross(sub(a, o), sub(b, o)));
            }
            for c in ring {
                let g = &mut shape.normals[c.1 as usize];
                *g = add(*g, n);
            }
        }
        shape.normals.iter_mut().for_each(|n| *n = normalize(*n));
    }

    /// The points with drags applied, one after the other.
    /// The rest shape with every live vertex put where `place` says
    /// (a posed rig's skin), normals made again.
    pub fn placed(&self, place: impl Fn(u32, V3) -> V3) -> Arc<Shape> {
        let mut out = (*self.rest).clone();
        for &v in &self.vertices {
            if let Some(p) = out.pos.get_mut(v as usize) {
                *p = place(v, *p);
            }
        }
        self.smooth(&mut out);
        Arc::new(out)
    }

    pub fn shape(&self, drags: &[Deform]) -> Arc<Shape> {
        if drags.is_empty() {
            return self.rest.clone();
        }
        let mut out = (*self.rest).clone();
        for d in drags {
            for (i, &v) in d.vertices.iter().enumerate() {
                if let Some(p) = out.pos.get_mut(v as usize) {
                    *p = d.apply_at(i, *p);
                }
            }
        }
        self.smooth(&mut out);
        Arc::new(out)
    }
}

// ----- what is drawn -----

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shading {
    /// Only the edges.
    Wire,
    /// Plain grey, lit from the eye.
    Solid,
    /// Grey one can see through.
    Xray,
    /// The material's colour, lit from the eye.
    Textured,
    /// The whole material under three lights and a sky.
    #[default]
    Lit,
}

/// A colour with how much of it there is, display-encoded.
pub type Ink = [f32; 4];

/// What is chosen, by id.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    /// Empty outside weight painting. One influence per vertex slot.
    pub weights: Vec<f32>,
    /// Rest segments in view coordinates and whether they are active.
    pub bones: Vec<([V3; 2], bool)>,
    pub vertices: Vec<bool>,
    pub edges: Vec<bool>,
    pub faces: Vec<bool>,
    /// Hidden out of the way (H): not drawn. By id, like the above.
    pub hidden_vertices: Vec<bool>,
    pub hidden_edges: Vec<bool>,
    pub hidden_faces: Vec<bool>,
    /// Edge marks by edge slot (G4.23): [`TAG_SHARP`], [`TAG_SEAM`] and
    /// [`TAG_CREASE`] bits. Empty when marks are not shown.
    pub tags: Vec<u8>,
}

/// An edge marked sharp: drawn cyan.
pub const TAG_SHARP: u8 = 1;
/// A UV seam: drawn red.
pub const TAG_SEAM: u8 = 2;
/// A crease: drawn magenta.
pub const TAG_CREASE: u8 = 4;

/// The colour a marked edge is drawn in; a seam shows over sharp over crease.
pub fn tag_ink(tag: u8) -> Option<Ink> {
    if tag & TAG_SEAM != 0 {
        Some([0.96, 0.27, 0.22, 1.0])
    } else if tag & TAG_SHARP != 0 {
        Some([0.25, 0.86, 1.0, 1.0])
    } else if tag & TAG_CREASE != 0 {
        Some([0.93, 0.36, 0.86, 1.0])
    } else {
        None
    }
}

fn on(list: &[bool], id: u32) -> bool {
    list.get(id as usize).copied().unwrap_or(false)
}

#[derive(Clone, Debug)]
pub struct Style {
    pub shading: Shading,
    /// Edges over a shaded picture.
    pub edges: bool,
    /// Every vertex as a dot.
    pub dots: bool,
    pub background: V3,
    pub edge: Ink,
    pub edge_on: Ink,
    pub face_on: Ink,
    pub dot: Ink,
    pub dot_on: Ink,
    /// The ground: its lines, the two through the middle, metres between
    /// lines, lines each way from the middle. Drawn in the plane that faces
    /// the viewer most squarely in a flat view, on the ground otherwise.
    pub grid: Option<(Ink, Ink, f32, i32)>,
    /// Pixels of the screen per pixel as designed.
    pub scale: f32,
    /// Four samples a pixel: for a picture that stays.
    pub fine: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            shading: Shading::Lit,
            edges: true,
            dots: false,
            background: [0.12; 3],
            edge: [0.05, 0.06, 0.08, 0.6],
            edge_on: [1.0, 0.6, 0.1, 1.0],
            face_on: [1.0, 0.55, 0.1, 0.5],
            dot: [0.6, 0.1, 0.7, 1.0],
            dot_on: [1.0, 1.0, 0.0, 1.0],
            grid: None,
            scale: 1.0,
            fine: true,
        }
    }
}

/// A picture, and what is at each of its pixels.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Blue, green, red, opaque.
    pub bgra: Vec<u8>,
    pub camera: Camera,
    faces: Vec<u32>,
    depth: Vec<f32>,
}

impl Frame {
    /// The face at a pixel.
    pub fn face_at(&self, x: f32, y: f32) -> Option<u32> {
        if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
            return None;
        }
        let f = self.faces[y as usize * self.width as usize + x as usize];
        (f != NO_FACE).then_some(f)
    }
    /// The faces seen in a rectangle of pixels.
    pub fn faces_in(&self, rect: [f32; 4]) -> Vec<u32> {
        let x0 = rect[0].max(0.0) as usize;
        let x1 = (rect[2].max(0.0).ceil() as usize).min(self.width as usize);
        let y1 = (rect[3].max(0.0).ceil() as usize).min(self.height as usize);
        let mut out = Vec::new();
        for y in rect[1].max(0.0) as usize..y1 {
            let row = y * self.width as usize;
            let mut last = NO_FACE;
            for &f in self.faces.get(row + x0.min(x1)..row + x1).unwrap_or_default() {
                if f != last && f != NO_FACE {
                    out.push(f);
                }
                last = f;
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    /// Whether a point on the surface is seen: not behind a face. Looks at
    /// the pixels round it, as a corner lies between pixels.
    pub fn sees(&self, at: [f32; 3]) -> bool {
        let (x, y) = (at[0].floor() as i64, at[1].floor() as i64);
        let (w, h) = (self.width as i64, self.height as i64);
        if x < 0 || y < 0 || x >= w || y >= h {
            return false;
        }
        let mut faces = false;
        for (x, y) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy))) {
            if x < 0 || y < 0 || x >= w || y >= h {
                continue;
            }
            let d = self.depth[(y * w + x) as usize];
            if d != f32::MIN {
                if d <= at[2] {
                    return true;
                }
                faces = true;
            }
        }
        // Nothing there hides it.
        !faces
    }
}

// ----- the raster -----

/// A triangle on its way to the picture.
#[derive(Clone, Copy)]
struct Flat {
    /// `a·x + b·y + c >= 0` inside, for each side.
    sides: [[f64; 3]; 3],
    /// Depth as a plane over the picture.
    depth: [f64; 3],
    /// Taken off it afterwards, so the edges drawn on it win.
    push: f32,
    rows: [i32; 2],
    tri: u32,
}

#[derive(Clone, Copy)]
struct Stroke {
    a: [f32; 3],
    b: [f32; 3],
    ink: Ink,
    width: f32,
    /// Drawn where something is in front of it too, this much.
    behind: f32,
}

#[derive(Clone, Copy)]
struct Dot {
    at: [f32; 3],
    half: f32,
    ink: Ink,
    behind: f32,
}

/// Draws pictures, keeping its working memory between them.
#[derive(Default)]
pub struct Renderer {
    seen: Vec<Option<[f32; 3]>>,
    flats: Vec<Flat>,
    /// [`Flat::push`] by triangle.
    push: Vec<f32>,
    strokes: Vec<Stroke>,
    dots: Vec<Dot>,
    bins: Vec<[Vec<u32>; 3]>,
    tiles: Vec<Tile>,
}

/// What one thread works in.
#[derive(Default)]
struct Tile {
    depth: Vec<f32>,
    tri: Vec<u32>,
    colour: Vec<V3>,
}

/// How many threads draw: a few, so the rest of the PC keeps running.
fn hands() -> usize {
    let all = std::thread::available_parallelism().map_or(2, |n| n.get());
    (all / 2).clamp(1, 8)
}

impl Renderer {
    /// Draws `geometry` (its points as in `shape`). `set` is the material,
    /// for a geometry made with UVs.
    pub fn draw(
        &mut self,
        geometry: &Geometry,
        shape: &Shape,
        set: Option<&TextureSet>,
        camera: &Camera,
        marks: &Marks,
        style: &Style,
    ) -> Frame {
        let (w, h) = (camera.size[0] as usize, camera.size[1] as usize);
        let (w, h) = (w.clamp(1, 8192), h.clamp(1, 8192));
        let aa = if style.fine { 2usize } else { 1 };
        let k = aa as f32;
        // Everything below is in samples.
        let cam = Camera { size: [(w * aa) as f32, (h * aa) as f32], ..*camera };
        self.prepare(geometry, shape, &cam, marks, style, k);
        let strip = STRIP * aa;
        let strips = h.div_ceil(STRIP);
        self.bins.resize_with(strips, Default::default);
        self.bins.iter_mut().flatten().for_each(Vec::clear);
        let mut put = |kind: usize, i: usize, y0: f32, y1: f32| {
            let last = strips as i64 - 1;
            let from = (y0 as i64).div_euclid(strip as i64).clamp(0, last);
            let to = (y1 as i64).div_euclid(strip as i64);
            if y1 < 0.0 || (y0 as i64).div_euclid(strip as i64) > last {
                return;
            }
            for s in from..=to.min(last) {
                self.bins[s as usize][kind].push(i as u32);
            }
        };
        for (i, f) in self.flats.iter().enumerate() {
            put(0, i, f.rows[0] as f32, f.rows[1] as f32);
        }
        for (i, s) in self.strokes.iter().enumerate() {
            let pad = s.width * 0.5 + 1.0;
            put(1, i, s.a[1].min(s.b[1]) - pad, s.a[1].max(s.b[1]) + pad);
        }
        for (i, d) in self.dots.iter().enumerate() {
            put(2, i, d.at[1] - d.half, d.at[1] + d.half);
        }

        let mut frame = Frame {
            width: w as u32,
            height: h as u32,
            bgra: vec![0; w * h * 4],
            camera: *camera,
            faces: vec![NO_FACE; w * h],
            depth: vec![f32::MIN; w * h],
        };
        let hands = hands().min(strips);
        self.tiles.resize_with(hands, Tile::default);
        let scene = Scene {
            geometry,
            shape,
            set: set.filter(|_| geometry.skin.is_some()),
            cam: &cam,
            marks,
            style,
            flats: &self.flats,
            push: &self.push,
            strokes: &self.strokes,
            dots: &self.dots,
            bins: &self.bins,
            lut: display_table(),
            aa,
        };
        // Each strip of the picture is handed to whichever thread is free.
        type Strip<'a> = (&'a mut [u8], &'a mut [u32], &'a mut [f32]);
        let rows: Vec<std::sync::Mutex<Strip>> = frame
            .bgra
            .chunks_mut(w * STRIP * 4)
            .zip(frame.faces.chunks_mut(w * STRIP))
            .zip(frame.depth.chunks_mut(w * STRIP))
            .map(|((a, b), c)| std::sync::Mutex::new((a, b, c)))
            .collect();
        let next = AtomicUsize::new(0);
        std::thread::scope(|s| {
            let (first, rest) = self.tiles.split_first_mut().expect("a thread");
            let (rows, next, scene) = (&rows, &next, &scene);
            let work = move |tile: &mut Tile| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(row) = rows.get(i) else { break };
                    let mut row = row.lock().unwrap_or_else(|e| e.into_inner());
                    let (bgra, faces, depth) = &mut *row;
                    scene.strip(i, w, tile, bgra, faces, depth);
                }
            };
            for tile in rest {
                s.spawn(move || work(tile));
            }
            work(first);
        });
        drop(rows);
        frame
    }

    /// Puts triangles, lines and dots in the picture's plane.
    fn prepare(
        &mut self,
        g: &Geometry,
        shape: &Shape,
        cam: &Camera,
        marks: &Marks,
        style: &Style,
        k: f32,
    ) {
        self.seen.clear();
        self.seen.extend(shape.pos.iter().map(|p| cam.project(*p)));
        self.flats.clear();
        let reach = len(sub(g.hi, g.lo)).max(1e-3);
        for (i, t) in g.tris.iter().enumerate() {
            if on(&marks.hidden_faces, t.face) {
                continue;
            }
            let p = t.v.map(|v| self.seen[v as usize]);
            if let [Some(a), Some(b), Some(c)] = p {
                self.flats.extend(flat([a, b, c], i as u32, cam, reach));
                continue;
            }
            if p.iter().all(Option::is_none) {
                continue;
            }
            // Partly behind the eye: what is in front, one or two triangles.
            let q = t.v.map(|v| shape.pos[v as usize]);
            let z = q.map(|p| cam.distance(p) - cam.near() * 2.0);
            let mut cut = Vec::with_capacity(4);
            for i in 0..3 {
                let j = (i + 1) % 3;
                if z[i] > 0.0 {
                    cut.push(q[i]);
                }
                if (z[i] > 0.0) != (z[j] > 0.0) {
                    let s = z[i] / (z[i] - z[j]);
                    cut.push(add(scale(q[i], 1.0 - s), scale(q[j], s)));
                }
            }
            let cut: Vec<_> = cut.iter().filter_map(|p| cam.project(*p)).collect();
            for j in 1..cut.len().saturating_sub(1) {
                self.flats.extend(flat([cut[0], cut[j], cut[j + 1]], i as u32, cam, reach));
            }
        }

        self.push.clear();
        self.push.resize(g.tris.len(), 0.0);
        self.flats.iter().for_each(|f| self.push[f.tri as usize] = f.push);

        self.strokes.clear();
        let px = style.scale * k;
        if let Some((ink, middle, step, count)) = style.grid {
            let (u, v) = match [0, 1, 2].map(|i| cam.back[i].abs() > 0.99) {
                [true, _, _] if cam.flat => (2, 1),
                [_, _, true] if cam.flat => (0, 1),
                _ => (0, 2),
            };
            let far = step * count as f32;
            for i in -count..=count {
                for (a, b) in [(u, v), (v, u)] {
                    let (mut p, mut q) = ([0.0; 3], [0.0; 3]);
                    (p[a], q[a]) = (step * i as f32, step * i as f32);
                    (p[b], q[b]) = (-far, far);
                    let ink = if i == 0 { middle } else { ink };
                    if let Some((a, b)) = line(cam, p, q) {
                        // Where the model is drawn solid it hides the grid.
                        let behind = if style.shading == Shading::Wire { 1.0 } else { 0.0 };
                        self.strokes.push(Stroke { a, b, ink, width: px, behind });
                    }
                }
            }
        }
        let through = match style.shading {
            Shading::Wire => 1.0,
            Shading::Xray => 0.45,
            _ => 0.0,
        };
        let edges = style.edges || matches!(style.shading, Shading::Wire | Shading::Xray);
        let mut top = Vec::new();
        for e in &g.edges {
            let chosen = on(&marks.edges, e.id);
            let tag = marks.tags.get(e.id as usize).copied().and_then(tag_ink);
            if !(edges || chosen || tag.is_some()) || on(&marks.hidden_edges, e.id) {
                continue;
            }
            let ends = (self.seen[e.a as usize], self.seen[e.b as usize]);
            let (a, b) = match ends {
                (Some(a), Some(b)) => (a, b),
                (None, None) => continue,
                _ => {
                    let at = |v: u32| shape.pos[v as usize];
                    let Some(cut) = line(cam, at(e.a), at(e.b)) else { continue };
                    cut
                }
            };
            let stroke = |ink: Ink, width: f32| Stroke { a, b, ink, width, behind: through };
            if chosen {
                top.push(stroke(style.edge_on, 1.8 * px));
            } else if let Some(ink) = tag {
                top.push(stroke(ink, 2.0 * px));
            } else {
                self.strokes.push(stroke(style.edge, if e.border { 1.5 } else { 1.0 } * px));
            }
        }
        self.strokes.append(&mut top);
        self.dots.clear();
        for &([head, tail], active) in &marks.bones {
            let Some((a, b)) = line(cam, head, tail) else { continue };
            let ink = if active { [0.3, 1., 0.65, 1.] } else { [0.85, 0.9, 1., 0.9] };
            for at in [a, b] {
                if at[0] >= 0. && at[1] >= 0. && at[0] < cam.size[0] && at[1] < cam.size[1] {
                    self.dots.push(Dot {
                        at,
                        half: 4. * px,
                        ink: [0.035, 0.055, 0.09, 1.],
                        behind: 1.,
                    });
                    self.dots.push(Dot { at, half: 2.5 * px, ink, behind: 1. });
                }
            }
            for (width, ink) in [(5., [0.035, 0.055, 0.09, 0.95]), (2.5, ink)] {
                self.strokes.push(Stroke { a, b, ink, width: width * px, behind: 1. });
            }
        }

        let any = style.dots || marks.vertices.iter().any(|v| *v);
        if any {
            let mut top = Vec::new();
            // Finer dots on a dense model, or they hide it.
            let part = if g.vertices.len() > 2500 { 0.4 } else { 1.0 };
            for &v in &g.vertices {
                let Some(at) = self.seen[v as usize] else { continue };
                if on(&marks.hidden_vertices, v) {
                    continue;
                }
                let chosen = on(&marks.vertices, v);
                if chosen {
                    top.push(Dot { at, half: 2.5 * part * px, ink: style.dot_on, behind: through });
                } else if style.dots {
                    self.dots.push(Dot {
                        at,
                        half: 1.5 * part * px,
                        ink: style.dot,
                        behind: through,
                    });
                }
            }
            self.dots.append(&mut top);
        }
    }
}

/// A line's two ends in the picture, cut off behind the eye.
fn line(cam: &Camera, p: V3, q: V3) -> Option<([f32; 3], [f32; 3])> {
    if cam.flat {
        return Some((cam.project(p)?, cam.project(q)?));
    }
    let near = cam.near() * 20.0;
    let (a, b) = (cam.distance(p) - near, cam.distance(q) - near);
    if a <= 0.0 && b <= 0.0 {
        return None;
    }
    let at = |s: f32| add(scale(p, 1.0 - s), scale(q, s));
    let p2 = if a <= 0.0 { at(a / (a - b)) } else { p };
    let q2 = if b <= 0.0 { at(a / (a - b)) } else { q };
    Some((cam.project(p2)?, cam.project(q2)?))
}

fn flat(p: [[f32; 3]; 3], tri: u32, cam: &Camera, reach: f32) -> Option<Flat> {
    let lo = p[0][1].min(p[1][1]).min(p[2][1]);
    let hi = p[0][1].max(p[1][1]).max(p[2][1]);
    let left = p[0][0].min(p[1][0]).min(p[2][0]);
    let right = p[0][0].max(p[1][0]).max(p[2][0]);
    if hi < 0.0 || right < 0.0 || lo >= cam.size[1] || left >= cam.size[0] {
        return None;
    }
    let q = p.map(|v| v.map(f64::from));
    let side = |a: [f64; 3], b: [f64; 3]| [a[1] - b[1], b[0] - a[0], a[0] * b[1] - b[0] * a[1]];
    let area =
        (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[1][1] - q[0][1]) * (q[2][0] - q[0][0]);
    if area.abs() < 1e-9 {
        return None;
    }
    let q = if area > 0.0 { q } else { [q[0], q[2], q[1]] };
    let area = area.abs();
    let sides = [side(q[0], q[1]), side(q[1], q[2]), side(q[2], q[0])];
    // Each corner weighs by the side across from it.
    let depth: [f64; 3] = std::array::from_fn(|i| {
        (sides[1][i] * q[0][2] + sides[2][i] * q[1][2] + sides[0][i] * q[2][2]) / area
    });
    let near = q[0][2].max(q[1][2]).max(q[2][2]);
    let unit = if cam.flat { f64::from(reach) } else { near.abs() };
    let slope = depth[0].abs().max(depth[1].abs());
    let push = (slope * 1.5).min(unit * 0.01) + unit * 4e-4;
    Some(Flat {
        sides,
        depth,
        push: push as f32,
        rows: [lo.floor().max(-1.0) as i32, hi.ceil().min(1e6) as i32],
        tri,
    })
}

/// Linear light to a display value, by table.
fn display_table() -> &'static [f32; 1025] {
    static TABLE: std::sync::OnceLock<[f32; 1025]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|i| to_display((i as f32 / 1024.0).powi(2))))
}

struct Scene<'a> {
    geometry: &'a Geometry,
    shape: &'a Shape,
    set: Option<&'a TextureSet>,
    cam: &'a Camera,
    marks: &'a Marks,
    style: &'a Style,
    flats: &'a [Flat],
    push: &'a [f32],
    strokes: &'a [Stroke],
    dots: &'a [Dot],
    bins: &'a [[Vec<u32>; 3]],
    lut: &'static [f32; 1025],
    aa: usize,
}

fn mix(c: &mut V3, with: Ink, part: f32) {
    let k = with[3] * part;
    for i in 0..3 {
        c[i] += (with[i] - c[i]) * k;
    }
}

/// A texture's first values at a place, smoothly, without allocating.
fn sample(set: &TextureSet, c: Channel, uv: V2) -> V3 {
    let img = set.get(c);
    let (w, h) = (img.width, img.height);
    let place = |v: f32, n: u32| {
        let v = v.clamp(0.0, 1.0) * n as f32 - 0.5;
        let a = v.floor();
        let at = |i: f32| i.clamp(0.0, (n - 1) as f32) as u32;
        (at(a), at(a + 1.0), v - a)
    };
    let ((x0, x1, fx), (y0, y1, fy)) = (place(uv[0], w), place(uv[1], h));
    let mut out = [0.0; 3];
    for (x, y, part) in [
        (x0, y0, (1.0 - fx) * (1.0 - fy)),
        (x1, y0, fx * (1.0 - fy)),
        (x0, y1, (1.0 - fx) * fy),
        (x1, y1, fx * fy),
    ] {
        for (o, v) in out.iter_mut().zip(img.get(x, y)) {
            *o += v * part;
        }
    }
    out
}

impl Scene<'_> {
    /// Draws strip `n` of the picture, `w` pixels wide.
    fn strip(
        &self,
        n: usize,
        w: usize,
        tile: &mut Tile,
        bgra: &mut [u8],
        faces: &mut [u32],
        depth: &mut [f32],
    ) {
        let aa = self.aa;
        let rows = faces.len() / w;
        let (sw, sh) = (w * aa, rows * aa);
        let top = (n * STRIP * aa) as i32;
        tile.depth.clear();
        tile.depth.resize(sw * sh, f32::MIN);
        tile.tri.clear();
        tile.tri.resize(sw * sh, u32::MAX);
        tile.colour.clear();
        tile.colour.resize(sw * sh, self.style.background);
        let [flats, strokes, dots] = &self.bins[n];
        for &i in flats {
            let f = &self.flats[i as usize];
            let y0 = (f.rows[0] - top).max(0);
            let y1 = (f.rows[1] - top).min(sh as i32 - 1);
            for y in y0..=y1 {
                let cy = f64::from(y + top) + 0.5;
                let (mut from, mut to) = (0.0f64, sw as f64);
                for [a, b, c] in f.sides {
                    let rest = b * cy + c;
                    // Where the side crosses the row, as a pixel's number.
                    if a > 0.0 {
                        from = from.max((-rest / a - 0.5).ceil());
                    } else if a < 0.0 {
                        to = to.min((-rest / a - 0.5).ceil());
                    } else if rest < 0.0 {
                        to = 0.0;
                    }
                }
                if from >= to {
                    continue;
                }
                let (from, to) = (from as usize, to as usize);
                let row = y as usize * sw;
                let dx = f.depth[0] as f32;
                let mut d =
                    (f.depth[0] * (from as f64 + 0.5) + f.depth[1] * cy + f.depth[2]) as f32;
                let depths = &mut tile.depth[row + from..row + to];
                let tris = &mut tile.tri[row + from..row + to];
                for (z, t) in depths.iter_mut().zip(tris) {
                    if d > *z {
                        *z = d;
                        *t = f.tri;
                    }
                    d += dx;
                }
            }
        }
        for (z, t) in tile.depth.iter_mut().zip(&tile.tri) {
            if *t != u32::MAX {
                *z -= self.push[*t as usize];
            }
        }
        if self.style.shading != Shading::Wire || !self.marks.faces.is_empty() {
            self.paint(top, sw, tile);
        }
        for &i in strokes {
            self.stroke(&self.strokes[i as usize], top, sw, sh, tile);
        }
        for &i in dots {
            self.dot(&self.dots[i as usize], top, sw, sh, tile);
        }
        // Samples to pixels; the first sample says what the pixel is.
        for y in 0..rows {
            for x in 0..w {
                let first = y * aa * sw + x * aa;
                let c = if aa == 1 {
                    tile.colour[first]
                } else {
                    let s = &tile.colour;
                    let sum = |k: usize| {
                        s[first][k] + s[first + 1][k] + s[first + sw][k] + s[first + sw + 1][k]
                    };
                    [sum(0) * 0.25, sum(1) * 0.25, sum(2) * 0.25]
                };
                let at = y * w + x;
                let out = &mut bgra[at * 4..at * 4 + 4];
                for k in 0..3 {
                    out[k] = (c[2 - k] * 255.0 + 0.5) as u8;
                }
                out[3] = 255;
                let t = tile.tri[first];
                faces[at] =
                    if t == u32::MAX { NO_FACE } else { self.geometry.tris[t as usize].face };
                depth[at] = tile.depth[first];
            }
        }
    }

    /// Shades the samples a triangle won.
    fn paint(&self, top: i32, sw: usize, tile: &mut Tile) {
        let (style, marks, cam) = (self.style, self.marks, self.cam);
        let mut last = u32::MAX;
        let mut s = Shade::default();
        for (i, (c, &t)) in tile.colour.iter_mut().zip(&tile.tri).enumerate() {
            if t == u32::MAX {
                continue;
            }
            if t != last {
                last = t;
                s = self.ready(t);
            }
            if style.shading != Shading::Wire {
                let (x, y) = ((i % sw) as f32 + 0.5, (i / sw) as f32 + top as f32 + 0.5);
                let k = cam.half / (cam.size[1] * 0.5);
                let (x, y) = ((x - cam.size[0] * 0.5) * k, (cam.size[1] * 0.5 - y) * k);
                let side = add(scale(cam.right, x), scale(cam.up, y));
                let (o, d) = if cam.flat {
                    (add(cam.eye, side), scale(cam.back, -1.0))
                } else {
                    (cam.eye, sub(side, cam.back))
                };
                let down = dot(s.normal, d);
                let far = if down == 0.0 { 0.0 } else { dot(s.normal, sub(s.at, o)) / down };
                let r = sub(add(o, scale(d, far)), s.at);
                let (b1, b2) = (dot(r, s.u).clamp(0.0, 1.0), dot(r, s.v).clamp(0.0, 1.0));
                let b0 = (1.0 - b1 - b2).max(0.0);
                let mut n = [0, 1, 2].map(|k| s.n[0][k] * b0 + s.n[1][k] * b1 + s.n[2][k] * b2);
                n = normalize(n);
                let view = normalize(scale(d, -1.0));
                // A face seen from behind is lit as if it faced the eye.
                if down > 0.0 {
                    n = scale(n, -1.0);
                }
                let uv = |skin: &Skin| {
                    let q = skin.uv[t as usize];
                    [0, 1].map(|k| q[0][k] * b0 + q[1][k] * b1 + q[2][k] * b2)
                };
                let skin = self.set.zip(self.geometry.skin.as_ref());
                let light = match style.shading {
                    Shading::Lit => {
                        let mut base = [0.393, 0.407, 0.448];
                        let (mut rough, mut metal, mut ao, mut glow) = (0.75, 0.0, 1.0, [0.0; 3]);
                        if let Some((set, skin)) = skin {
                            let uv = uv(skin);
                            let get = |c| sample(set, c, uv);
                            base = get(Channel::BaseColor).map(to_linear);
                            glow = get(Channel::Emissive).map(to_linear);
                            (rough, metal) =
                                (get(Channel::Roughness)[0], get(Channel::Metallic)[0]);
                            ao = get(Channel::Ao)[0];
                            let t = skin.tangent[t as usize];
                            let tan = [0, 1, 2].map(|k| t[0][k] * b0 + t[1][k] * b1 + t[2][k] * b2);
                            let tan = normalize(sub(tan, scale(n, dot(n, tan))));
                            let bit = scale(cross(n, tan), t[0][3]);
                            let m = get(Channel::Normal).map(|c| c * 2.0 - 1.0);
                            n = normalize(add(
                                add(scale(tan, m[0]), scale(bit, m[1])),
                                scale(n, m[2]),
                            ));
                        }
                        let l = shade(n, view, base, rough, metal, ao);
                        add(l, glow)
                    }
                    _ => {
                        let mut base = [0.28; 3];
                        if style.shading == Shading::Textured
                            && let Some((set, skin)) = skin
                        {
                            base = sample(set, Channel::BaseColor, uv(skin)).map(to_linear);
                        }
                        // One light at the eye, a little up and to the left.
                        let l = dot(n, view).max(0.0);
                        let m = dot(n, s.lamp).max(0.0);
                        scale(base, 0.12 + 0.55 * l + 0.45 * m)
                    }
                };
                let shown = if marks.weights.is_empty() {
                    light.map(|v| self.lut[(v.clamp(0.0, 1.0).sqrt() * 1024.0) as usize])
                } else {
                    let [a, b, c] = self.geometry.tris[t as usize]
                        .v
                        .map(|v| marks.weights.get(v as usize).copied().unwrap_or_default());
                    let w = (a * b0 + b * b1 + c * b2).clamp(0., 1.);
                    let lit = 0.65 + 0.35 * dot(n, view).abs();
                    scale(
                        [
                            0.08 + 0.92 * w,
                            0.22 + 0.72 * (1. - (2. * w - 1.).abs()),
                            0.89 - 0.78 * w,
                        ],
                        lit,
                    )
                };
                if style.shading == Shading::Xray {
                    mix(c, [shown[0], shown[1], shown[2], 0.45], 1.0);
                } else {
                    *c = shown;
                }
            }
            let face = self.geometry.tris[t as usize].face;
            let wire = if style.shading == Shading::Wire { 0.45 } else { 1.0 };
            if on(&marks.faces, face) {
                mix(c, style.face_on, wire);
            }
        }
    }

    fn ready(&self, t: u32) -> Shade {
        let tri = self.geometry.tris[t as usize];
        let p = tri.v.map(|v| self.shape.pos[v as usize]);
        let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
        let normal = cross(e1, e2);
        let nn = dot(normal, normal).max(1e-30);
        Shade {
            at: p[0],
            normal,
            u: scale(cross(e2, normal), 1.0 / nn),
            v: scale(cross(normal, e1), 1.0 / nn),
            n: tri.n.map(|n| self.shape.normals[n as usize]),
            lamp: normalize(add(
                self.cam.back,
                add(scale(self.cam.up, 0.8), scale(self.cam.right, -0.6)),
            )),
        }
    }

    /// A line with soft sides, hidden by what is in front of it.
    fn stroke(&self, s: &Stroke, top: i32, sw: usize, sh: usize, tile: &mut Tile) {
        let (dx, dy) = (s.b[0] - s.a[0], s.b[1] - s.a[1]);
        let long = dx.abs().max(dy.abs());
        if !long.is_finite() || long < 1e-3 {
            return;
        }
        let steep = dy.abs() > dx.abs();
        // `m` runs along the longer way, `n` across.
        let (m, n) = if steep { (1, 0) } else { (0, 1) };
        let (a, b) = if s.a[m] <= s.b[m] { (s.a, s.b) } else { (s.b, s.a) };
        let run = b[m] - a[m];
        let (slope, fall) = ((b[n] - a[n]) / run, (b[2] - a[2]) / run);
        // Straight across is narrower than along the picture's axis.
        let lean = (1.0 + slope * slope).sqrt();
        let half = s.width * 0.5;
        let (offset, limit) = if steep { (top as f32, sh) } else { (0.0, sw) };
        let mut from = a[m] - offset;
        let mut to = b[m] - offset;
        if !steep {
            // Only the stretch inside this strip.
            let pad = half * lean + 1.0;
            let (y0, y1) = (top as f32 - pad, (top + sh as i32) as f32 + pad);
            if slope.abs() > 1e-6 {
                let (p, q) = (a[0] + (y0 - a[1]) / slope, a[0] + (y1 - a[1]) / slope);
                from = from.max(p.min(q));
                to = to.min(p.max(q));
            } else if a[1] < y0 || a[1] > y1 {
                return;
            }
        }
        let from = from.max(0.0) as usize;
        let to = to.min(limit as f32 - 1.0);
        if to < 0.0 {
            return;
        }
        for i in from..=to as usize {
            let along = i as f32 + 0.5 + offset - a[m];
            let along = along.clamp(0.0, run);
            let across = a[n] + slope * along;
            let d = a[2] + fall * along;
            let reach = half * lean + 0.5;
            let low = (across - reach).floor() as i32;
            let high = (across + reach).floor() as i32;
            for j in low..=high {
                let away = (j as f32 + 0.5 - across).abs() / lean;
                let cover = (half + 0.5 - away).clamp(0.0, 1.0).min(s.width);
                if cover <= 0.0 {
                    continue;
                }
                let (x, y) = if steep { (j, i as i32) } else { (i as i32, j - top) };
                if x < 0 || y < 0 || x >= sw as i32 || y >= sh as i32 {
                    continue;
                }
                let at = y as usize * sw + x as usize;
                let part = if tile.depth[at] <= d { 1.0 } else { s.behind };
                if part > 0.0 {
                    mix(&mut tile.colour[at], s.ink, cover * part);
                }
            }
        }
    }

    fn dot(&self, d: &Dot, top: i32, sw: usize, sh: usize, tile: &mut Tile) {
        let (cx, cy) = (d.at[0].floor() as i32, d.at[1].floor() as i32);
        // The surface round a corner falls away from it: the nearest of the
        // pixels beside it decides. A dot can hang over from the next strip:
        // then the nearest rows of this one do.
        let y = cy - top;
        let (mut seen, mut faces) = (false, false);
        for (dx, dy) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1)] {
            let (x, y) = (cx + dx, (y + dy).clamp(0, sh as i32 - 1));
            if x >= 0 && x < sw as i32 {
                let z = tile.depth[y as usize * sw + x as usize];
                faces |= z != f32::MIN;
                seen |= z != f32::MIN && z <= d.at[2];
            }
        }
        let part = if seen || !faces { 1.0 } else { d.behind };
        if part <= 0.0 {
            return;
        }
        let r = d.half.round() as i32;
        for y in (y - r).max(0)..(y + r + 1).min(sh as i32) {
            for x in (cx - r).max(0)..(cx + r + 1).min(sw as i32) {
                mix(&mut tile.colour[y as usize * sw + x as usize], d.ink, part);
            }
        }
    }
}

/// A triangle's plane and normals, ready for its pixels.
#[derive(Clone, Copy, Default)]
struct Shade {
    at: V3,
    normal: V3,
    u: V3,
    v: V3,
    n: [V3; 3],
    lamp: V3,
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_geom::edges::Mark;

    /// Two quads side by side, folded 10° along the edge they share.
    fn folded() -> (Mesh, bhippi_geom::EdgeId) {
        let lift = 10f32.to_radians().sin();
        let pts = [
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [2., 0., lift],
            [2., 1., lift],
        ];
        let m = Mesh::build(&pts, &[vec![0, 1, 2, 3], vec![1, 4, 5, 2]]).unwrap();
        let shared = m
            .edges()
            .find(|&e| {
                let (a, b) = m.edge_vertices(e);
                let mut k = [a.0, b.0];
                k.sort();
                k == [1, 2]
            })
            .unwrap();
        (m, shared)
    }

    #[test]
    fn sharp_edges_split_the_drawn_normals() {
        let (mut m, shared) = folded();
        let g = Geometry::new(&m, None);
        // Smooth over the shallow fold: one normal a vertex.
        assert_eq!(g.rest.normals.len(), 6);
        m.marks.set(shared, Mark { sharp: true, ..Mark::default() });
        let g = Geometry::new(&m, None);
        // The fold's two vertices get a normal on each side.
        assert_eq!(g.rest.normals.len(), 8);
        // Each side is flat, so each side's normal is its face's.
        let flat: Vec<_> = g.rest.normals.iter().filter(|n| n[2] > 0.9999).collect();
        assert_eq!(flat.len(), 4, "{:?}", g.rest.normals);
        // A seam alone changes nothing.
        m.marks.set(shared, Mark { seam: true, ..Mark::default() });
        assert_eq!(Geometry::new(&m, None).rest.normals.len(), 6);
    }

    #[test]
    fn sharp_edges_split_the_exported_normals() {
        let (mut m, shared) = folded();
        let smooth = crate::surface::corner_normals(&m, 40.0);
        let f: Vec<_> = m.faces().collect();
        // Corner 1 of face 0 and corner 0 of face 1 are vertex 1.
        assert_eq!(smooth[f[0].index()][1], smooth[f[1].index()][0]);
        m.marks.set(shared, Mark { sharp: true, ..Mark::default() });
        let sharp = crate::surface::corner_normals(&m, 40.0);
        let (a, b) = (sharp[f[0].index()][1], sharp[f[1].index()][0]);
        assert!(dot(a, b) < 0.999, "{a:?} {b:?}");
        assert!(a[2] > 0.9999, "the flat side keeps its own normal: {a:?}");
        // Elsewhere still smooth: the far corners keep their faces' normal.
        assert_eq!(sharp[f[0].index()][0], smooth[f[0].index()][0]);
        // 180° means the cage's directions: marks are not read there.
        assert_eq!(
            crate::surface::corner_normals(&m, 180.0)[f[0].index()][1],
            smooth[f[0].index()][1]
        );
    }
}
