//! Small pictures of a project's files for the Content panel: models,
//! materials on a ball, prefabs, images and the waves of sounds. Each is
//! drawn once and kept in the project's cache. A kept picture counts only
//! while the file and everything it is drawn from are unchanged, so what is
//! shown is never out of date. Kept pictures are read without the viewer,
//! from any thread.

use std::collections::{HashSet, VecDeque};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::SystemTime;

use bhippi_engine::files::{MaterialFile, project_files, stamp};
use bhippi_engine::render::{MeshRenderer, math, shapes};
use bhippi_engine::viewer::{View, Viewer};
use bhippi_formats::picture::{self, Pixels};
use bhippi_formats::{Material, Mesh, Model, Texture};
use image::RgbaImage;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::waves::{self, Wave};

/// Change it when a picture of the same file comes out differently.
const LOOK: &str = "4";
const FOLDER: &str = ".bhippi/cache/pictures";
/// How much of the picture the thing fills, across or up.
const FILL: f32 = 0.86;
const BACKDROP: f32 = 0.2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Model,
    /// A model that has only its lists so far.
    Lists,
    Material,
    Prefab,
    Image,
    Sound,
}

fn sort(path: &str) -> Option<Sort> {
    let low = path.to_lowercase();
    let ends = |list: &[&str]| list.iter().any(|e| low.ends_with(e));
    Some(if ends(&[".glb", ".gltf"]) {
        Sort::Model
    } else if ends(&[".model.txt"]) {
        Sort::Lists
    } else if ends(&[".mat.json", ".material.json"]) {
        Sort::Material
    } else if ends(&[".prefab.json"]) {
        Sort::Prefab
    } else if waves::is_sound(path) {
        Sort::Sound
    } else if picture::is_picture_file(Path::new(path)) {
        Sort::Image
    } else {
        return None;
    })
}

/// Whether [`Pictures`] can draw it. A level's picture comes from the
/// viewport instead ([`Pictures::keep_for`]).
pub fn has_picture(path: &str) -> bool {
    sort(path).is_some()
}

fn hash(text: &str) -> String {
    Sha256::digest(text).iter().take(10).map(|b| format!("{b:02x}")).collect()
}

/// `path` beside `file`, when it stays inside the project.
fn beside(file: &str, path: &str) -> Option<String> {
    let mut at: Vec<&str> = file.split('/').collect();
    at.pop();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                at.pop()?;
            }
            p => at.push(p),
        }
    }
    Some(at.join("/"))
}

/// The JSON of a glTF, without its data.
fn gltf_json(file: &Path) -> Option<Value> {
    const MOST: u64 = 64 << 20;
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("gltf")) {
        return serde_json::from_slice(&std::fs::read(file).ok()?).ok();
    }
    let mut f = std::fs::File::open(file).ok()?;
    let mut head = [0; 20];
    f.read_exact(&mut head).ok()?;
    let size = u64::from(u32::from_le_bytes(head[12..16].try_into().ok()?));
    if &head[..4] != b"glTF" || size > MOST {
        return None;
    }
    let mut json = Vec::new();
    f.take(size).read_to_end(&mut json).ok()?;
    serde_json::from_slice(&json).ok()
}

/// The other project files a file's picture is drawn from.
fn parts(root: &Path, path: &str, what: Sort) -> Vec<String> {
    let json = || serde_json::from_slice::<Value>(&std::fs::read(root.join(path)).ok()?).ok();
    let mut found: Vec<String> = match what {
        Sort::Image | Sort::Sound => Vec::new(),
        Sort::Lists => {
            let stem = path.trim_end_matches(".model.txt");
            [".paint.txt", ".base.txt"].map(|e| format!("{stem}{e}")).into()
        }
        Sort::Model => gltf_json(&root.join(path))
            .iter()
            .flat_map(|j| ["buffers", "images"].map(|k| j[k].as_array().cloned()))
            .flatten()
            .flatten()
            .filter_map(|v| v["uri"].as_str().map(String::from))
            .filter(|u| !u.starts_with("data:"))
            .filter_map(|u| beside(path, &u.replace("%20", " ")))
            .collect(),
        Sort::Material => json()
            .iter()
            .flat_map(|j| {
                ["base_color_texture", "normal_texture"]
                    .map(|k| j[k].as_str())
                    .map(|s| s.map(String::from))
            })
            .flatten()
            .collect(),
        Sort::Prefab => {
            let mut models = Vec::new();
            for e in json().iter().flat_map(|j| j["entities"].as_array().cloned()).flatten() {
                if let Some(m) = e["components"]["mesh"]["model"].as_str() {
                    models.push(m.to_string());
                    models.extend(sort(m).map(|s| parts(root, m, s)).unwrap_or_default());
                }
            }
            models
        }
    };
    found.sort();
    found.dedup();
    found
}

/// Where a file's picture is kept now: the first half of the name stands for
/// the file, the second for what it and its parts are at the moment.
fn place(root: &Path, path: &str, size: u32) -> Option<PathBuf> {
    let what = sort(path);
    let nanos =
        |t: SystemTime| t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let (at, bytes) = stamp(root, path)?;
    let mut state = format!("{LOOK} {} {size} {} {bytes}", bhippi_formats::READERS_TAG, nanos(at));
    for part in what.map(|w| parts(root, path, w)).unwrap_or_default() {
        let s = stamp(root, &part).map_or((0, 0), |s| (nanos(s.0), s.1));
        state.push_str(&format!("\n{part} {} {}", s.0, s.1));
    }
    Some(root.join(FOLDER).join(format!("{}-{}.png", hash(path), hash(&state))))
}

fn read_png(at: &Path, size: u32) -> Option<RgbaImage> {
    let p = image::open(at).ok()?.into_rgba8();
    (p.width() > 0 && p.width() <= size * 4).then_some(p)
}

/// The kept picture of a file as it is now, if there is one: no viewer, and
/// safe from any thread.
pub fn kept_picture(root: &Path, path: &str, size: u32) -> Option<RgbaImage> {
    read_png(&place(root, path, size)?, size)
}

/// How loud a sound is along its length: kept, or read now (long music takes
/// a moment, so not on the UI's thread) and kept.
pub fn kept_wave(root: &Path, path: &str) -> Result<Wave, String> {
    let at = || place(root, path, 0).map(|p| p.with_extension("wave"));
    let before = at();
    let kept = before.as_ref().and_then(|p| Wave::from_bytes(&std::fs::read(p).ok()?));
    if let Some(w) = kept {
        return Ok(w);
    }
    let wave = waves::read(&root.join(path))?;
    if let Some(p) = before.filter(|p| at().as_ref() == Some(p)) {
        write(&p, &wave.to_bytes());
    }
    Ok(wave)
}

/// Keeps a picture; an empty file says that there is nothing to draw.
fn keep(at: &Path, picture: Option<&RgbaImage>) {
    let mut bytes = std::io::Cursor::new(Vec::new());
    if let Some(p) = picture
        && p.write_to(&mut bytes, image::ImageFormat::Png).is_err()
    {
        return;
    }
    write(at, &bytes.into_inner());
}

/// Writes a kept file whole or not at all, and drops the older ones of the
/// same thing. It is only a cache: a folder that cannot be written is no
/// fault.
fn write(at: &Path, bytes: &[u8]) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let (Some(folder), Some(name)) = (at.parent(), at.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    if std::fs::create_dir_all(folder).is_err() {
        return;
    }
    if let Some(ignore) = folder.parent().map(|c| c.join(".gitignore")).filter(|i| !i.exists()) {
        let _ = std::fs::write(ignore, "*\n");
    }
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let part = folder.join(format!("{name}.{}-{n}.part", std::process::id()));
    if std::fs::write(&part, bytes).is_err() || std::fs::rename(&part, at).is_err() {
        let _ = std::fs::remove_file(&part);
        return;
    }
    let own = name.split('-').next().unwrap_or(name);
    for old in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = old.file_name();
        let file = Path::new(&file);
        let same = file.to_string_lossy().starts_with(own) && file.extension() == at.extension();
        if same && file != Path::new(name) {
            let _ = std::fs::remove_file(old.path());
        }
    }
}

/// Drops the pictures of files that are gone, and what a crash left behind.
fn sweep(root: &Path) {
    let known: HashSet<String> = project_files(root).iter().map(|f| hash(f)).collect();
    for old in std::fs::read_dir(root.join(FOLDER)).into_iter().flatten().flatten() {
        let name = old.file_name();
        let name = name.to_string_lossy();
        let own = name.split_once('-').map(|(a, _)| a);
        let half_done = name.ends_with(".part")
            && old
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 60));
        if half_done
            || ((name.ends_with(".png") || name.ends_with(".wave"))
                && own.is_none_or(|o| !known.contains(o)))
        {
            let _ = std::fs::remove_file(old.path());
        }
    }
}

/// What the viewer still has to draw, or the finished picture.
enum Made {
    Scene(Box<Model>),
    Picture(RgbaImage),
}

/// Textures no finer than a small picture can show: less to send, and the
/// graphics card is done sooner.
fn lighter(mut model: Model) -> Made {
    const MOST: u32 = 512;
    for t in &mut model.textures {
        let side = t.width.max(t.height);
        if side > MOST
            && let Some(full) = RgbaImage::from_raw(t.width, t.height, std::mem::take(&mut t.rgba))
        {
            let less = |v: u32| (v * MOST / side).max(1);
            let small = image::imageops::thumbnail(&full, less(t.width), less(t.height));
            (t.width, t.height, t.rgba) = (small.width(), small.height(), small.into_raw());
        }
    }
    Made::Scene(Box::new(model))
}

/// Everything that needs no graphics card, so it can run beside the viewer.
fn make(root: &Path, path: &str, size: u32) -> Option<Made> {
    let file = root.join(path);
    Some(match sort(path)? {
        Sort::Model => lighter(bhippi_formats::read(&file).ok()?),
        Sort::Lists => {
            let stem = path.trim_end_matches(".model.txt");
            let list = |e: &str| std::fs::read_to_string(root.join(format!("{stem}{e}")));
            let name = stem.rsplit('/').next().unwrap_or(stem);
            let model = list(".model.txt").ok()?;
            let (paint, base) = (list(".paint.txt"), list(".base.txt"));
            let glb = crate::asset_tools::glb_of(
                name,
                model,
                paint.unwrap_or_default(),
                base.unwrap_or_default(),
            );
            let own = format!("bhippi-picture-{}-{}.glb", std::process::id(), hash(path));
            let at = std::env::temp_dir().join(own);
            std::fs::write(&at, glb.ok()?).ok()?;
            let read = bhippi_formats::read(&at);
            let _ = std::fs::remove_file(&at);
            lighter(read.ok()?)
        }
        Sort::Material => lighter(ball(root, path)?),
        Sort::Prefab => lighter(prefab(root, path)?),
        Sort::Sound => Made::Picture(waves::picture(&kept_wave(root, path).ok()?, size)),
        Sort::Image => {
            let s = picture::thumbnail(&file, size).ok()?;
            match s.pixels {
                Pixels::Rgba8(p) => Made::Picture(RgbaImage::from_raw(s.width, s.height, p)?),
                _ => return None,
            }
        }
    })
}

fn shape(p: bhippi_engine::render::Primitive) -> Mesh {
    let s = shapes::build(p);
    Mesh {
        positions: s.positions,
        normals: s.normals,
        uvs: s.uvs,
        indices: s.indices,
        material: Some(0),
        ..Mesh::default()
    }
}

/// A material shown on a ball.
fn ball(root: &Path, path: &str) -> Option<Model> {
    let m: MaterialFile = serde_json::from_slice(&std::fs::read(root.join(path)).ok()?).ok()?;
    let mut model = Model::default();
    let mut texture = |file: &Option<String>| {
        let s = picture::thumbnail(&root.join(file.as_ref()?), 1024).ok()?;
        let Pixels::Rgba8(rgba) = s.pixels else { return None };
        model.textures.push(Texture { width: s.width, height: s.height, rgba });
        Some(model.textures.len() - 1)
    };
    let (base_color_texture, normal_texture) =
        (texture(&m.base_color_texture), texture(&m.normal_texture));
    model.materials.push(Material {
        base_color: m.base_color,
        base_color_texture,
        normal_texture,
        metallic: m.metallic,
        roughness: m.roughness,
        emissive: m.emissive,
        ..Material::default()
    });
    model.meshes.push(shape(bhippi_engine::render::Primitive::Sphere));
    Some(model)
}

/// A prefab's shapes and models put together.
fn prefab(root: &Path, path: &str) -> Option<Model> {
    let text = std::fs::read_to_string(root.join(path)).ok()?;
    let world = bhippi_engine::world::load_scene(&text, &bhippi_engine::registry(), path).ok()?;
    let mut all = Model::default();
    for e in world.walk() {
        let Some(mesh) = world.get::<MeshRenderer>(e).filter(|m| m.visible) else { continue };
        let mut part = match (&mesh.model, mesh.primitive) {
            (Some(file), _) => match bhippi_formats::read(&root.join(file)) {
                Ok(m) => m,
                Err(_) => continue,
            },
            (None, Some(p)) => {
                let c = mesh.surface.color;
                let linear = |v: f32| bhippi_texture::preview::to_linear(v);
                Model {
                    meshes: vec![shape(p)],
                    materials: vec![Material {
                        base_color: [linear(c[0]), linear(c[1]), linear(c[2]), c[3]],
                        metallic: mesh.surface.metallic,
                        roughness: mesh.surface.roughness,
                        emissive: mesh.surface.emissive,
                        ..Material::default()
                    }],
                    ..Model::default()
                }
            }
            _ => continue,
        };
        let at = world.world_matrix(e);
        for m in &mut part.meshes {
            // Placed as it stands; only its own motion needs the bones.
            (m.skin, m.morphs) = (None, Vec::new());
            m.positions.iter_mut().for_each(|p| *p = math::point(&at, *p));
            m.normals.iter_mut().for_each(|n| *n = turned(&at, *n));
            m.material = m.material.map(|i| i + all.materials.len());
        }
        let first = all.textures.len();
        for m in &mut part.materials {
            m.texture_slots().into_iter().flatten().for_each(|t| *t += first);
            if let Some(t) = mesh.tint {
                (0..4).for_each(|i| m.base_color[i] *= t[i]);
            }
        }
        all.meshes.append(&mut part.meshes);
        all.materials.append(&mut part.materials);
        all.textures.append(&mut part.textures);
    }
    (!all.meshes.is_empty()).then_some(all)
}

/// A normal under a transform that may stretch.
fn turned(m: &[[f32; 4]; 4], n: [f32; 3]) -> [f32; 3] {
    let col = |i: usize| [m[i][0], m[i][1], m[i][2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let k: Vec<f32> = (0..3).map(|i| n[i] / dot(col(i), col(i)).max(1e-12)).collect();
    let v: Vec<f32> = (0..3).map(|r| (0..3).map(|i| col(i)[r] * k[i]).sum()).collect();
    let len = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    [v[0] / len, v[1] / len, v[2] / len]
}

/// Turns and places `view` so that the points themselves, not a ball round
/// them, fill the picture: flat, tall and tiny things all show large.
fn fit(view: &mut View, points: &[[f32; 3]]) {
    let (cy, sy, cp, sp) = (view.yaw.cos(), view.yaw.sin(), view.pitch.cos(), view.pitch.sin());
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (right, up, back) = ([cy, 0., -sy], [-sp * sy, cp, -sp * cy], [cp * sy, sp, cp * cy]);
    let mut range = [[f32::MAX, f32::MIN]; 3];
    let seen: Vec<[f32; 3]> = points
        .iter()
        .map(|p| [dot(*p, right), dot(*p, up), dot(*p, back)])
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .inspect(|p| (0..3).for_each(|i| range[i] = [range[i][0].min(p[i]), range[i][1].max(p[i])]))
        .collect();
    if seen.is_empty() {
        return;
    }
    let mut mid = range.map(|r| (r[0] + r[1]) / 2.);
    let tan = (view.fov / 2.).tan();
    let wide = tan * view.width as f32 / view.height.max(1) as f32;
    let mut far = 1e-4f32;
    for _ in 0..4 {
        far = seen.iter().fold(1e-4, |d: f32, p| {
            let (x, y, z) = ((p[0] - mid[0]).abs(), (p[1] - mid[1]).abs(), p[2] - mid[2]);
            d.max(z + x / (wide * FILL)).max(z + y / (tan * FILL))
        });
        // Near parts look larger: the middle moves until both sides match.
        for i in 0..2 {
            let on = |p: &[f32; 3]| (p[i] - mid[i]) / (far - (p[2] - mid[2])).max(1e-6);
            let (lo, hi) =
                seen.iter().map(on).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
            mid[i] += (lo + hi) / 2. * far;
        }
    }
    view.target = [0, 1, 2].map(|r| right[r] * mid[0] + up[r] * mid[1] + back[r] * mid[2]);
    view.distance = far;
}

/// The points that decide the framing: enough of them, never all of a huge
/// mesh.
fn outline(model: &Model) -> Vec<[f32; 3]> {
    const MOST: usize = 60_000;
    let all: usize = model.meshes.iter().map(|m| m.positions.len()).sum();
    let step = all.div_ceil(MOST).max(1);
    let mut points: Vec<[f32; 3]> =
        model.meshes.iter().flat_map(|m| m.positions.iter().step_by(step).copied()).collect();
    if step > 1 {
        // What was skipped can stick out only where a side is furthest.
        for m in &model.meshes {
            for i in 0..3 {
                let by = |a: &&[f32; 3], b: &&[f32; 3]| a[i].total_cmp(&b[i]);
                points.extend(m.positions.iter().min_by(by));
                points.extend(m.positions.iter().max_by(by));
            }
        }
    }
    points
}

/// Draws small pictures and keeps them, so a project opened again shows them
/// at once. The viewer is made for the first one that needs it.
pub struct Pictures {
    root: PathBuf,
    size: u32,
    viewer: Option<Viewer>,
}

impl Pictures {
    pub fn new(root: PathBuf, size: u32) -> Self {
        Self { root, size, viewer: None }
    }

    /// Lets go of the viewer (graphics memory) until it is needed again.
    pub fn rest(&mut self) {
        self.viewer = None;
    }

    /// The kept picture of a file, if there is one.
    pub fn read(&self, path: &str) -> Option<RgbaImage> {
        kept_picture(&self.root, path, self.size)
    }

    /// Keeps a picture made elsewhere (a level as the viewport showed it).
    pub fn keep_for(&self, path: &str, picture: &RgbaImage) {
        if let Some(at) = place(&self.root, path, self.size) {
            keep(&at, Some(picture));
        }
    }

    /// The picture of a file, kept or drawn now; `None` when it has none.
    pub fn draw(&mut self, path: &str) -> Option<RgbaImage> {
        // A file saved again while it is drawn is drawn once more.
        for _ in 0..2 {
            let at = place(&self.root, path, self.size)?;
            if let Some(p) = read_png(&at, self.size) {
                return Some(p);
            }
            if known_empty(&at) {
                return None;
            }
            let made = make(&self.root, path, self.size);
            if let Ok(p) = self.finish(path, &at, made) {
                return p;
            }
        }
        None
    }

    /// Draws what is left to draw, and keeps it when the file is still the
    /// same (else: `Err`).
    fn finish(
        &mut self,
        path: &str,
        at: &Path,
        made: Option<Made>,
    ) -> Result<Option<RgbaImage>, ()> {
        let drawn = match made {
            Some(Made::Picture(p)) => Some(p),
            Some(Made::Scene(m)) => match self.shoot(*m) {
                Some(p) => Some(p),
                // No graphics card to draw with: not the file's fault.
                None if self.viewer.is_none() => return Ok(None),
                None => None,
            },
            None => None,
        };
        if place(&self.root, path, self.size).as_deref() != Some(at) {
            return Err(());
        }
        keep(at, drawn.as_ref());
        Ok(drawn)
    }

    fn shoot(&mut self, mut model: Model) -> Option<RgbaImage> {
        if self.viewer.is_none() {
            self.viewer = crate::asset_tools::studio_viewer().ok();
        }
        let viewer = self.viewer.as_mut()?;
        let (lo, hi) = model.bounds()?;
        let mut view = View::framing((lo, hi), self.size, self.size);
        // Flat things are seen from higher up, or little of them shows.
        let wide = (hi[0] - lo[0]).min(hi[2] - lo[2]).max(1e-9);
        let flat = 1. - ((hi[1] - lo[1]) / wide / 0.35).min(1.);
        (view.yaw, view.pitch) = (35f32.to_radians(), (22. + 26. * flat).to_radians());
        fit(&mut view, &outline(&model));
        view.background = [bhippi_texture::preview::to_linear(BACKDROP); 3];
        view.true_material = true;
        view.exposure = 1.;
        view.overlays.gizmo = false;
        let mut draw = |model: &Model| {
            viewer.set_model(model);
            let f = viewer.render(&view).ok()?;
            let rgba =
                f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            RgbaImage::from_raw(f.width, f.height, rgba)
        };
        let mut all = draw(&model)?;
        // The viewer draws glass and water solid: what stands behind them is
        // drawn once more without them and shows through.
        let alpha = |m: &Mesh| {
            let material = m.material.and_then(|i| model.materials.get(i));
            material.map_or(1., |m| m.base_color[3].clamp(0., 1.))
        };
        let clear: Vec<f32> = model.meshes.iter().map(alpha).filter(|a| *a < 0.98).collect();
        if !clear.is_empty() && clear.len() < model.meshes.len() {
            // Never so faint that it cannot be seen.
            let through = (clear.iter().sum::<f32>() / clear.len() as f32).max(0.25);
            let solid: Vec<bool> = model.meshes.iter().map(|m| alpha(m) >= 0.98).collect();
            let solid = std::cell::RefCell::new(solid.into_iter());
            model.keep_meshes(|_| solid.borrow_mut().next().unwrap_or(true));
            let behind = draw(&model)?;
            for (a, b) in all.iter_mut().zip(behind.iter()) {
                *a = (f32::from(*a) * through + f32::from(*b) * (1. - through)).round() as u8;
            }
        }
        Some(all)
    }

    /// Draws every picture that is missing, in the order given, and drops
    /// those of files that are gone. `stop` is asked before each; `each` gets
    /// the new ones. Files are read beside the drawing, so it goes faster
    /// without a second viewer.
    pub fn fill(
        &mut self,
        files: &[String],
        stop: &(dyn Fn() -> bool + Sync),
        mut each: impl FnMut(&str, RgbaImage),
    ) {
        sweep(&self.root);
        let (root, size) = (self.root.clone(), self.size);
        let missing: VecDeque<(String, PathBuf)> = files
            .iter()
            .filter(|f| has_picture(f))
            .filter_map(|f| Some((f.clone(), place(&root, f, size)?)))
            .filter(|(_, at)| !at.exists())
            .collect();
        let missing = std::sync::Mutex::new(missing);
        // One model waits at most: big ones do not pile up in memory.
        let (tell, told) = mpsc::sync_channel::<(String, PathBuf, Option<Made>)>(1);
        std::thread::scope(|s| {
            for _ in 0..2 {
                let (tell, missing, root) = (tell.clone(), &missing, &root);
                s.spawn(move || {
                    while !stop() {
                        let next = missing.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                        let Some((path, at)) = next else { return };
                        let made = make(root, &path, size);
                        if tell.send((path, at, made)).is_err() {
                            return;
                        }
                    }
                });
            }
            drop(tell);
            // Owned here, so readers that wait to send end when this stops.
            let told = told;
            while let Ok((path, at, made)) = told.recv() {
                if stop() {
                    return;
                }
                let p = match self.finish(&path, &at, made) {
                    Ok(p) => p,
                    Err(()) => self.draw(&path),
                };
                if let Some(p) = p {
                    each(&path, p);
                }
            }
        });
    }
}

/// It was tried before and there is nothing to draw.
fn known_empty(at: &Path) -> bool {
    std::fs::metadata(at).is_ok_and(|m| m.len() == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waves::tests::wav;

    #[test]
    fn a_picture_is_kept_until_its_file_changes() {
        let d = std::env::temp_dir().join(format!("bhippi-pictures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("assets/textures")).unwrap();
        let file = "assets/textures/red.png";
        let paint = |side, c| RgbaImage::from_pixel(side, side, image::Rgba(c)).save(d.join(file));
        paint(64, [255, 0, 0, 255]).unwrap();
        let mut p = Pictures::new(d.clone(), 32);
        assert!(p.read(file).is_none());
        let drawn = p.draw(file).unwrap();
        assert_eq!((drawn.width(), drawn.get_pixel(5, 5).0), (32, [255, 0, 0, 255]));
        assert_eq!(p.read(file), Some(drawn));
        assert!(!project_files(&d).iter().any(|f| f.contains("cache")), "not part of the game");
        paint(80, [0, 0, 255, 255]).unwrap();
        assert!(p.read(file).is_none());
        assert_eq!(p.draw(file).unwrap().get_pixel(5, 5).0, [0, 0, 255, 255]);
        assert!(p.draw("assets/textures/none.png").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bhippi-kept-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn put(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
        let at = root.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
    }

    fn kept(root: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(root.join(FOLDER))
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_change_in_what_a_thing_is_made_of_counts() {
        let d = folder("parts");
        put(
            &d,
            "materials/wood.mat.json",
            r#"{"version":1,"base_color_texture":"assets/textures/w.png"}"#,
        );
        put(
            &d,
            "assets/models/a.gltf",
            r#"{"buffers":[{"uri":"bin/a%20b.bin"},{"uri":"data:x"}],"images":[{"uri":"../textures/w.png"}]}"#,
        );
        put(&d, "assets/models/b.model.txt", "box");
        let json = br#"{"images":[{"uri":"skin.png"}]}"#;
        let mut glb = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
        glb.extend((json.len() as u32).to_le_bytes());
        glb.extend(b"JSON");
        glb.extend(json);
        put(&d, "assets/models/c.glb", glb);
        put(
            &d,
            "prefabs/p.prefab.json",
            r#"{"entities":[{"components":{"mesh":{"model":"assets/models/a.gltf"}}}]}"#,
        );
        for (path, changes) in [
            ("materials/wood.mat.json", &["assets/textures/w.png"][..]),
            ("assets/models/a.gltf", &["assets/models/bin/a b.bin", "assets/textures/w.png"]),
            (
                "assets/models/b.model.txt",
                &["assets/models/b.paint.txt", "assets/models/b.base.txt"],
            ),
            ("assets/models/c.glb", &["assets/models/skin.png"]),
            ("prefabs/p.prefab.json", &["assets/models/a.gltf", "assets/models/bin/a b.bin"]),
        ] {
            for part in changes {
                let before = place(&d, path, 64).unwrap();
                put(&d, "assets/textures/other.png", "other");
                assert_eq!(place(&d, path, 64).unwrap(), before);
                let mut bytes = std::fs::read(d.join(part)).unwrap_or_default();
                bytes.push(b' ');
                put(&d, part, bytes);
                assert_ne!(place(&d, path, 64).unwrap(), before, "{path} is made of {part}");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_cache_is_right_small_and_filled_once() {
        let d = folder("cache");
        let (red, tone) = ("assets/textures/red.png", "assets/audio/tone.wav");
        std::fs::create_dir_all(d.join("assets/textures")).unwrap();
        let paint = |side| RgbaImage::from_pixel(side, side, image::Rgba([255, 0, 0, 255]));
        paint(40).save(d.join(red)).unwrap();
        put(&d, tone, wav(8000, 1, 8000, |t, _| (t * 900.).sin()));
        put(&d, "assets/textures/bad.png", "not a picture");
        put(&d, "scripts/a.ts", "");
        let files = project_files(&d);
        let mut p = Pictures::new(d.clone(), 32);
        let fill = |p: &mut Pictures, most: usize| {
            let (mut new, done) = (Vec::new(), AtomicU32::new(0));
            let files = project_files(&d);
            p.fill(&files, &|| done.load(Ordering::Relaxed) as usize >= most, |path, _| {
                new.push(path.to_string());
                done.fetch_add(1, Ordering::Relaxed);
            });
            new.sort();
            new
        };
        assert_eq!(fill(&mut p, 0).len(), 0, "stopped before it began");
        assert_eq!(fill(&mut p, 9), [tone, red]);
        assert!(fill(&mut p, 9).is_empty(), "all kept, the bad one is not tried again");
        assert!(p.draw("assets/textures/bad.png").is_none());
        // Two pictures, one wave and the mark of the bad one.
        assert_eq!(kept(&d).len(), 4, "{:?}", kept(&d));
        assert!(kept_wave(&d, tone).unwrap().frames == 8000 && kept(&d).len() == 4);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| assert!(kept_picture(&d, red, 32).is_some()));
            }
        });
        // A damaged kept file is made again.
        let at = place(&d, red, 32).unwrap();
        std::fs::write(&at, b"\x89PNG broken").unwrap();
        assert!(kept_picture(&d, red, 32).is_none());
        assert_eq!(p.draw(red).unwrap().get_pixel(9, 9).0, [255, 0, 0, 255]);
        assert!(kept_picture(&d, red, 32).is_some());
        // So is a wave; a changed file leaves nothing old behind.
        std::fs::write(place(&d, tone, 0).unwrap().with_extension("wave"), "x").unwrap();
        assert!(kept_wave(&d, tone).is_ok());
        paint(50).save(d.join(red)).unwrap();
        assert!(kept_picture(&d, red, 32).is_none() && p.draw(red).is_some());
        assert_eq!(kept(&d).len(), 4);
        // Nor does one that is gone, or the old kind of cache.
        std::fs::remove_file(d.join(tone)).unwrap();
        put(&d, &format!("{FOLDER}/0123456789abcdef01234567.png"), "old");
        fill(&mut p, 9);
        assert_eq!(kept(&d).len(), 2, "{:?} of {files:?}", kept(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn things_of_every_shape_fill_the_picture() {
        for (wide, tall, deep) in
            [(1., 1., 1.), (10., 0.01, 10.), (0.1, 9., 0.1), (1e-3, 2e-3, 1e-3), (9e4, 1e4, 4e4)]
        {
            let points: Vec<[f32; 3]> = (0..8)
                .map(|i| {
                    let side = |b: i32, s: f32| if i >> b & 1 == 1 { s } else { 0. };
                    [5. * wide + side(0, wide), side(1, tall), side(2, deep)]
                })
                .collect();
            let mut v = View::framing(([0.; 3], [1.; 3]), 100, 100);
            (v.yaw, v.pitch) = (0.6, 0.38);
            fit(&mut v, &points);
            let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let (cy, sy, cp, sp) = (v.yaw.cos(), v.yaw.sin(), v.pitch.cos(), v.pitch.sin());
            let axes = [[cy, 0., -sy], [-sp * sy, cp, -sp * cy], [cp * sy, sp, cp * cy]];
            let mut range = [[9f32, -9f32]; 2];
            for p in &points {
                let p = [0, 1, 2].map(|i| p[i] - v.target[i]);
                let away = (v.distance - dot(p, axes[2])) * (v.fov / 2.).tan();
                for (i, r) in range.iter_mut().enumerate() {
                    let at = dot(p, axes[i]) / away;
                    *r = [r[0].min(at), r[1].max(at)];
                }
            }
            let most = range.iter().flatten().fold(0f32, |a, v| a.max(v.abs()));
            assert!((most - FILL).abs() < 0.03, "{wide} {tall} {deep}: {range:?}");
            assert!(range.iter().all(|r| (r[0] + r[1]).abs() < 0.06), "in the middle: {range:?}");
        }
    }

    /// Looks at real files: `BHIPPI_PICTURES=<copy of a project>` and
    /// `BHIPPI_SHEET=<picture to write>`. Drops the copy's kept pictures.
    #[test]
    #[ignore = "needs a project and a graphics card"]
    fn a_sheet_of_a_project() {
        let (Ok(root), Ok(out)) = (std::env::var("BHIPPI_PICTURES"), std::env::var("BHIPPI_SHEET"))
        else {
            return;
        };
        let root = PathBuf::from(root);
        let _ = std::fs::remove_dir_all(root.join(FOLDER));
        let files: Vec<String> = crate::content::list(&root)
            .into_iter()
            .map(|i| i.path)
            .filter(|p| has_picture(p))
            .collect();
        let models: Vec<String> =
            files.iter().filter(|f| sort(f) == Some(Sort::Model)).take(30).cloned().collect();
        let mut p = Pictures::new(root.clone(), 192);
        let began = std::time::Instant::now();
        let mut new = 0;
        p.fill(&models, &|| false, |_, _| new += 1);
        eprintln!("{new} of {} models filled in {:?}", models.len(), began.elapsed());
        let began = std::time::Instant::now();
        let warm = models.iter().filter(|m| kept_picture(&root, m, 192).is_some()).count();
        eprintln!("{warm} kept pictures read in {:?}", began.elapsed());
        let _ = std::fs::remove_dir_all(root.join(FOLDER));
        let began = std::time::Instant::now();
        models.iter().for_each(|m| drop(p.draw(m)));
        eprintln!("one by one: {:?}", began.elapsed());
        let began = std::time::Instant::now();
        p.fill(&files, &|| false, |_, _| ());
        eprintln!("the other {} in {:?}", files.len() - models.len(), began.elapsed());
        let across = 10;
        let mut sheet = RgbaImage::from_pixel(
            across * 200,
            (files.len() as u32).div_ceil(across) * 200,
            image::Rgba([38, 38, 40, 255]),
        );
        for (i, f) in files.iter().enumerate() {
            let Some(one) = kept_picture(&root, f, 192) else {
                eprintln!("no picture: {f}");
                continue;
            };
            let (x, y) = (i as u32 % across * 200 + 4, i as u32 / across * 200 + 4);
            image::imageops::overlay(&mut sheet, &one, i64::from(x), i64::from(y));
            eprintln!("{},{}: {f}", i / 10, i % 10);
        }
        sheet.save(out).unwrap();
    }
}
