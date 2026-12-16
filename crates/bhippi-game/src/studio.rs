//! Model mode and Paint mode without the UI (engine plan G3.13): one asset
//! open for editing. Every edit is a line in the same command lists agents
//! write with `model_run` and `paint_run`, through the same code, so a
//! person and an agent can take turns on one asset.
//!
//! The view is drawn on the CPU. Each pixel knows its face, which gives
//! exact picking, polygon edges and the highlight of what is selected.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_engine::world::EngineError;
use bhippi_geom::{FaceId, ops};
use bhippi_texture::preview::{NO_FACE, PreviewOptions, preview_faces};
use image::{Rgba, RgbaImage};
use serde_json::json;

use crate::asset_tools::{
    Asset, AssetTools, MODEL, NO_PICTURE, PAINT, Place, plain_clay, steps, to8,
};

/// Where an editor keeps its assets.
const FOLDER: &str = "assets/models";
/// Texture size of an asset first painted here.
const RESOLUTION: u32 = 512;

/// Where the view is seen from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Degrees round the up axis, and above the ground.
    pub yaw: f32,
    pub pitch: f32,
    /// In radii of the asset.
    pub distance: f32,
    /// What is behind it, display-encoded.
    pub background: [f32; 3],
}

impl Default for Look {
    fn default() -> Self {
        Self { yaw: 35.0, pitch: 25.0, distance: 4.0, background: [0.12; 3] }
    }
}

/// How the faces are marked in the view.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    /// Draw the edges of the polygons.
    pub edges: bool,
    pub selected: Vec<u32>,
    /// Display-encoded colour of the selection.
    pub colour: [f32; 3],
}

/// A picture of the asset, and the face at each pixel.
pub struct View {
    pub image: RgbaImage,
    faces: Vec<u32>,
}

impl View {
    /// The face at a place in the picture, both from 0 to 1.
    pub fn face_at(&self, x: f32, y: f32) -> Option<u32> {
        let (w, h) = self.image.dimensions();
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        let (x, y) = ((x * w as f32) as u32, (y * h as f32) as u32);
        self.faces.get((y * w + x) as usize).copied().filter(|f| *f != NO_FACE)
    }
}

/// A layer as the Paint panel lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerRow {
    pub name: String,
    pub visible: bool,
}

/// What the panels show about the asset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub model_steps: usize,
    pub paint_steps: usize,
    pub faces: usize,
    pub vertices: usize,
    /// Width, height and depth in metres.
    pub size_m: [f32; 3],
    /// Bottom to top.
    pub layers: Vec<LayerRow>,
    pub unwrapped: bool,
    pub baked: bool,
    /// What the checks found, and why the paint no longer fits.
    pub problems: Vec<String>,
}

/// When the two lists were written and how long they are.
pub type Stamp = [Option<(std::time::SystemTime, u64)>; 2];

/// One asset open in Model or Paint mode.
pub struct Studio {
    root: PathBuf,
    name: String,
    place: Place,
    tools: AssetTools,
}

/// The assets of a project that can be edited: those with a command list.
pub fn assets(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(MODEL).map(str::to_string))
        .collect();
    names.sort();
    names
}

/// A typed name as a file name: `Garden chair` is `garden-chair`.
pub fn file_name(typed: &str) -> Option<String> {
    let mut out = String::new();
    for c in typed.trim().to_lowercase().chars().take(48) {
        match c {
            'a'..='z' | '0'..='9' | '_' => out.push(c),
            _ if !out.ends_with('-') && !out.is_empty() => out.push('-'),
            _ => {}
        }
    }
    let out = out.trim_end_matches('-').to_string();
    (!out.is_empty()).then_some(out)
}

impl Studio {
    /// Opens `assets/models/<name>`, which need not exist yet.
    pub fn open(root: &Path, name: &str) -> Result<Self, EngineError> {
        let file = format!("{FOLDER}/{name}{MODEL}");
        let place = Place::of(root, &file)?
            .ok_or_else(|| EngineError::new("bad_name", file, "Not an asset's name."))?;
        Ok(Self {
            root: root.to_path_buf(),
            name: name.to_string(),
            place,
            tools: AssetTools::default(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn asset(&self) -> Result<Option<Arc<Asset>>, EngineError> {
        self.tools.load(&self.place)
    }

    fn file(&self, paint: bool) -> String {
        self.place.shown(if paint { PAINT } else { MODEL })
    }

    fn edit(&self, paint: bool, mut args: serde_json::Value) -> Result<(), EngineError> {
        args["file"] = json!(self.file(paint));
        args[NO_PICTURE] = json!(true);
        if paint && self.place.read(PAINT)?.is_none() {
            args["resolution"] = json!(RESOLUTION);
        }
        self.tools.call(&self.root, if paint { "paint_run" } else { "model_run" }, &args)?;
        Ok(())
    }

    /// Runs commands, all or none. Paint that needs UVs or baked maps
    /// first makes them.
    pub fn run(&self, paint: bool, commands: &[String]) -> Result<(), EngineError> {
        let mut all = Vec::new();
        if paint {
            let facts = self.facts()?;
            let starts = |w: &str| commands.iter().any(|c| c.trim_start().starts_with(w));
            if !facts.unwrapped && !starts("uv_unwrap") {
                all.push(format!("uv_unwrap resolution={RESOLUTION}"));
            }
            let from_bakes = starts("material_apply") || starts("mask_generator");
            if from_bakes && !facts.baked && !starts("bake") {
                all.push("bake".to_string());
            }
        }
        all.extend(commands.iter().cloned());
        if paint {
            // New UVs lose the bakes, which the masks of a material need.
            let has = |w: &str| all.iter().any(|c| c.trim_start().starts_with(w));
            if has("uv_unwrap") && !has("bake") && self.facts()?.baked {
                all.push("bake".to_string());
            }
        }
        self.edit(paint, json!({ "commands": all }))
    }

    /// Takes the last step of the mode's list back.
    pub fn undo(&self, paint: bool) -> Result<(), EngineError> {
        let text = self.place.read(if paint { PAINT } else { MODEL })?.unwrap_or_default();
        // The first lines of the lists are their headers.
        let facts = self.facts()?;
        let have = if paint { facts.paint_steps } else { facts.model_steps };
        if have == 0 || steps(&text).next().is_none() {
            return Err(EngineError::new("nothing_to_undo", self.file(paint), "Nothing to undo."));
        }
        let back = |keep: usize| self.edit(paint, json!({ "commands": [], "keep_steps": keep }));
        match back(have - 1) {
            // That was the bake an unwrap brought along: both go.
            Err(e) if e.code == "no_bake" && have > 1 => back(have - 2),
            done => done,
        }
    }

    /// When the lists were last written, by anyone.
    pub fn stamp(&self) -> Stamp {
        [MODEL, PAINT].map(|s| {
            let m = std::fs::metadata(self.place.path(s)).ok()?;
            Some((m.modified().ok()?, m.len()))
        })
    }

    pub fn facts(&self) -> Result<Facts, EngineError> {
        let Some(asset) = self.asset()? else { return Ok(Facts::default()) };
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in asset.mesh.vertices().filter_map(|v| asset.mesh.position(v)) {
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
            }
        }
        let some = asset.mesh.vertex_count() > 0;
        let mut facts = Facts {
            model_steps: asset.history.applied(),
            faces: asset.mesh.face_count(),
            vertices: asset.mesh.vertex_count(),
            size_m: [0, 1, 2].map(|k| if some { hi[k] - lo[k] } else { 0.0 }),
            problems: asset
                .history
                .checks(&bhippi_geom::check::Budget::default())
                .iter()
                .map(ToString::to_string)
                .collect(),
            ..Facts::default()
        };
        if let Some(paint) = &asset.paint {
            let text = self.place.read(PAINT)?.unwrap_or_default();
            facts.paint_steps = steps(&text).count();
            facts.unwrapped = paint.doc.uv().is_some();
            facts.baked = paint.doc.bakes().is_some();
            let layers = &paint.doc.stack().layers;
            facts.layers = layers
                .iter()
                .map(|l| LayerRow { name: l.name.clone(), visible: l.visible })
                .collect();
        }
        if let Some(p) = &asset.problem {
            facts.problems.push(format!("The paint does not fit the mesh any more: {}", p.message));
        }
        Ok(facts)
    }

    /// Draws the asset, `size` pixels square. `None` while it has no faces.
    pub fn draw(&self, size: u32, look: &Look, marks: &Marks) -> Result<Option<View>, EngineError> {
        let Some(asset) = self.asset()?.filter(|a| a.mesh.face_count() > 0) else {
            return Ok(None);
        };
        let plain;
        let (uv, set) = match asset.set() {
            Some(p) => p,
            None => {
                plain = plain_clay(&asset.mesh);
                (&plain.0, &plain.1)
            }
        };
        let size = size.clamp(16, 2048);
        let options = PreviewOptions {
            size,
            yaw: look.yaw,
            pitch: look.pitch,
            distance: look.distance,
            background: look.background,
            ..PreviewOptions::default()
        };
        let (picture, faces) = preview_faces(&asset.mesh, uv, set, &options);
        let at = |x: u32, y: u32| faces[(y * size + x) as usize];
        let image = RgbaImage::from_fn(size, size, |x, y| {
            let (c, face) = (picture.get(x, y), at(x, y));
            let mut c = [c[0], c[1], c[2]];
            let mix = |c: &mut [f32; 3], with: [f32; 3], part: f32| {
                for k in 0..3 {
                    c[k] += (with[k] - c[k]) * part;
                }
            };
            let selected: HashSet<u32> = marks.selected.iter().copied().collect();
            let chosen = |f: u32| f != NO_FACE && selected.contains(&f);
            if chosen(face) {
                mix(&mut c, marks.colour, 0.45);
            }
            // The next pixel to the right or below is another face.
            let next = [(x + 1 < size).then(|| at(x + 1, y)), (y + 1 < size).then(|| at(x, y + 1))];
            if next.iter().flatten().any(|n| *n != face) {
                if chosen(face) != next.iter().flatten().any(|n| *n != face && chosen(*n)) {
                    mix(&mut c, marks.colour, 0.9);
                } else if marks.edges {
                    mix(&mut c, [0.05; 3], 0.55);
                }
            }
            Rgba([to8(c[0]), to8(c[1]), to8(c[2]), 255])
        });
        Ok(Some(View { image, faces }))
    }

    /// Where a new solid a metre wide stands clear of the asset: in the
    /// middle of an empty one, else to its right.
    pub fn free_place(&self) -> Result<f32, EngineError> {
        let Some(asset) = self.asset()? else { return Ok(0.0) };
        let xs = asset.mesh.vertices().filter_map(|v| asset.mesh.position(v)).map(|p| p[0]);
        let right = xs.fold(f32::MIN, f32::max);
        Ok(if right == f32::MIN { 0.0 } else { ((right + 0.7) * 100.0).round() / 100.0 })
    }

    /// Every face, to tell afterwards which ones a command added.
    pub fn face_ids(&self) -> Result<Vec<u32>, EngineError> {
        Ok(self.asset()?.map_or_else(Vec::new, |a| a.mesh.faces().map(|f| f.0).collect()))
    }

    /// The whole part a face belongs to.
    pub fn part_of(&self, face: u32) -> Result<Vec<u32>, EngineError> {
        Ok(match self.asset()? {
            Some(a) if a.mesh.has_face(FaceId(face)) => {
                ops::linked(&a.mesh, FaceId(face)).iter().map(|f| f.0).collect()
            }
            _ => Vec::new(),
        })
    }

    /// The edges round a selection of faces: what Bevel works on.
    pub fn outline(&self, faces: &[u32]) -> Result<Vec<u32>, EngineError> {
        let Some(asset) = self.asset()? else { return Ok(Vec::new()) };
        let mut sides: HashMap<u32, u32> = HashMap::new();
        for f in faces.iter().map(|f| FaceId(*f)).filter(|f| asset.mesh.has_face(*f)) {
            for h in asset.mesh.face_halfedges(f) {
                *sides.entry(h.edge().0).or_default() += 1;
            }
        }
        let mut edges: Vec<u32> =
            sides.into_iter().filter(|(_, n)| *n == 1).map(|(e, _)| e).collect();
        edges.sort_unstable();
        Ok(edges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn dir(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("bhippi-studio-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn one(line: &str) -> [String; 1] {
        [line.to_string()]
    }

    /// C23, Model mode: look from above, pick the top face where it is
    /// seen, extrude it; the list on disk is what an agent would write.
    #[test]
    fn a_face_is_picked_in_the_view_and_extruded() {
        let d = dir("model");
        let s = Studio::open(&d.0, "block").unwrap();
        assert!(s.draw(64, &Look::default(), &Marks::default()).unwrap().is_none());
        assert_eq!(s.facts().unwrap(), Facts::default());
        assert_eq!(s.free_place().unwrap(), 0.0);
        s.run(false, &one("box position=[0, 0, 0.5] size=[1, 1, 1]")).unwrap();
        let above = Look { pitch: 89.0, ..Look::default() };
        let view = s.draw(128, &above, &Marks::default()).unwrap().unwrap();
        let top = view.face_at(0.5, 0.5).expect("the top is in the middle");
        assert_eq!(view.face_at(0.01, 0.01), None);
        assert_eq!(view.face_at(1.5, 0.5), None);
        assert_eq!(s.outline(&[top]).unwrap().len(), 4);
        assert_eq!(s.part_of(top).unwrap().len(), 6);
        assert_eq!(s.free_place().unwrap(), 1.2);

        s.run(false, &one(&format!("extrude faces=[{top}] distance=0.5"))).unwrap();
        let facts = s.facts().unwrap();
        assert_eq!((facts.model_steps, facts.faces), (2, 10));
        assert!((facts.size_m[1] - 1.5).abs() < 1e-5, "{:?}", facts.size_m);
        assert!(facts.problems.is_empty(), "{:?}", facts.problems);
        let list = std::fs::read_to_string(d.0.join("assets/models/block.model.txt")).unwrap();
        assert!(list.contains("extrude"), "{list}");
        assert_eq!(assets(&d.0), ["block"]);

        // Opened afresh, as after a restart, and taken back step by step.
        let s = Studio::open(&d.0, "block").unwrap();
        s.undo(false).unwrap();
        assert_eq!(s.facts().unwrap().faces, 6);
        s.undo(false).unwrap();
        assert_eq!(s.undo(false).unwrap_err().code, "nothing_to_undo");
        // A refused command changes nothing.
        s.run(false, &one("cube position=[0, 0, 0.5] size=1")).unwrap();
        assert!(s.run(false, &one("extrude faces=[99] distance=1")).is_err());
        assert_eq!(s.facts().unwrap().model_steps, 1);
    }

    #[test]
    fn the_selection_and_the_edges_show() {
        let d = dir("marks");
        let s = Studio::open(&d.0, "block").unwrap();
        s.run(false, &one("cube position=[0, 0, 0.5] size=1")).unwrap();
        let look = Look::default();
        let plain = s.draw(128, &look, &Marks::default()).unwrap().unwrap();
        let face = plain.face_at(0.5, 0.6).unwrap();
        let marks = Marks { edges: false, selected: vec![face], colour: [0.0, 0.4, 1.0] };
        let marked = s.draw(128, &look, &marks).unwrap().unwrap();
        let (a, b) = (plain.image.get_pixel(64, 76), marked.image.get_pixel(64, 76));
        assert!(b[2] as i32 - b[0] as i32 > a[2] as i32 - a[0] as i32 + 40, "{a:?} {b:?}");
        let edges = Marks { edges: true, ..Marks::default() };
        let edged = s.draw(128, &look, &edges).unwrap().unwrap();
        let darker = plain.image.pixels().zip(edged.image.pixels()).filter(|(a, b)| b[0] < a[0]);
        assert!(darker.count() > 100);
    }

    /// C23, Paint mode: a material on a bare mesh brings its own UVs and
    /// bakes; layers are listed, hidden and taken away.
    #[test]
    fn a_material_is_put_on_and_its_layer_hidden() {
        let d = dir("paint");
        let s = Studio::open(&d.0, "block").unwrap();
        assert_eq!(s.run(true, &one("uv_unwrap")).unwrap_err().code, "no_mesh");
        s.run(false, &one("cube position=[0, 0, 0.5] size=1")).unwrap();
        s.run(true, &one("layer_add_fill name=red base_color=[0.8, 0.1, 0.1]")).unwrap();
        let facts = s.facts().unwrap();
        assert!(facts.unwrapped && !facts.baked);
        assert_eq!(facts.paint_steps, 2, "the unwrap and the fill");
        let look = Look::default();
        let mid = |s: &Studio| {
            let v = s.draw(64, &look, &Marks::default()).unwrap().unwrap();
            *v.image.get_pixel(32, 38)
        };
        let red = mid(&s);
        assert!(red[0] as i32 > red[2] as i32 + 60, "{red:?}");
        s.run(true, &one("layer_set layer=red visible=false")).unwrap();
        assert_eq!(s.facts().unwrap().layers, [LayerRow { name: "red".into(), visible: false }]);
        assert_ne!(mid(&s), red);
        s.undo(true).unwrap();
        assert_eq!(mid(&s), red);
        // New UVs keep the bakes a material's masks need.
        s.run(true, &one("material_apply name=rusty_iron")).unwrap();
        s.run(true, &one("uv_unwrap resolution=256")).unwrap();
        assert!(s.facts().unwrap().baked);
        s.undo(true).unwrap();
        s.undo(true).unwrap();
        // Modelling goes on under the paint.
        s.run(false, &one("move_faces faces=[0] by=[0, 0, 0.1]")).unwrap();
        assert_eq!(s.facts().unwrap().layers.len(), 1);
    }

    /// The editor and an agent change one asset at once: no step is lost,
    /// and the editor can tell that the agent wrote.
    #[test]
    fn two_hands_on_one_asset_lose_nothing() {
        let d = dir("hands");
        let (a, b) = (Studio::open(&d.0, "block").unwrap(), Studio::open(&d.0, "block").unwrap());
        let before = a.stamp();
        let add = |s: &Studio, side: f32| {
            for i in 0..8 {
                s.run(false, &one(&format!("cube position=[{i}, {side}, 0] size=0.5"))).unwrap();
            }
        };
        std::thread::scope(|t| {
            t.spawn(|| add(&a, 0.0));
            t.spawn(|| add(&b, 2.0));
        });
        assert_ne!(a.stamp(), before);
        assert_eq!(a.stamp(), b.stamp());
        assert_eq!(a.facts().unwrap().model_steps, 16);
        assert_eq!(a.facts().unwrap(), b.facts().unwrap());
    }

    #[test]
    fn typed_names_become_file_names() {
        assert_eq!(file_name(" Garden chair (2)").as_deref(), Some("garden-chair-2"));
        assert_eq!(file_name("../x").as_deref(), Some("x"));
        assert_eq!(file_name(" !? "), None);
    }
}
