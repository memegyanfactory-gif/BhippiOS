//! Model mode and Paint mode without the UI (engine plan G3.13): one asset
//! open for editing. Every edit is a line in the same command lists agents
//! write with `model_run` and `paint_run`, through the same code, so a
//! person and an agent can take turns on one asset.
//!
//! The view is drawn on the CPU (`bhippi_texture::view`). Each pixel knows
//! its face, which gives exact picking. A drag moves the drawn points and
//! runs one command when it ends. What is shown is Y up; the lists are Z up
//! ([`modelling`] turns one into the other).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bhippi_engine::world::EngineError;
use bhippi_geom::{Mesh, ops};
use serde_json::json;

use crate::asset_tools::{Asset, AssetTools, MODEL, NO_PICTURE, PAINT, Place, steps};

pub mod choose;
pub mod eye;
pub mod moving;
pub mod select;

pub use bhippi_geom as geom;
pub use bhippi_texture::pick::{self, Kind};
pub use bhippi_texture::view::{
    Camera, Deform, Frame, Geometry, Ink, Marks, Renderer, Shading, Shape, Style, TAG_CREASE,
    TAG_SEAM, TAG_SHARP,
};
pub use eye::{Eye, Side};
pub use select::{Chosen, How, Ids, Mode};

/// Where an editor keeps its assets.
const FOLDER: &str = "assets/models";
/// Texture size of an asset first painted here.
const RESOLUTION: u32 = 512;

type V3 = [f32; 3];

/// A place or a direction in the view, as the command lists have it.
pub fn modelling([x, y, z]: V3) -> V3 {
    [x, 0.0 - z, y]
}

/// The asset as it is drawn and picked: its mesh and what drawing needs,
/// made once per edit.
pub struct Model {
    asset: Arc<Asset>,
    pub geometry: Geometry,
    /// What the modifier stack makes of it (G4.26), when it has any on.
    pub result: Option<Arc<Geometry>>,
}

impl Model {
    /// Y up.
    pub fn mesh(&self) -> &Mesh {
        &self.asset.mesh
    }

    /// Draws it, with drags that are not commands yet.
    pub fn draw(
        &self,
        renderer: &mut Renderer,
        shape: &Shape,
        camera: &Camera,
        marks: &Marks,
        style: &Style,
    ) -> Frame {
        let set = self.asset.set().map(|s| s.1);
        renderer.draw(&self.geometry, shape, set, camera, marks, style)
    }

    /// Draws `result` shaded with this model's cage over it as lines. What
    /// the frame says is at each pixel is the cage's, so the cage is what
    /// a click picks.
    pub fn draw_over(
        &self,
        renderer: &mut Renderer,
        result: &Geometry,
        shape: &Shape,
        camera: &Camera,
        marks: &Marks,
        style: &Style,
    ) -> Frame {
        let plain = Style { edges: false, dots: false, ..style.clone() };
        let set = self.asset.set().map(|s| s.1).filter(|_| result.painted());
        let under = renderer.draw(result, &result.rest, set, camera, &Marks::default(), &plain);
        let lines = |back: f32| Style {
            shading: Shading::Wire,
            background: [back; 3],
            grid: None,
            ..style.clone()
        };
        let white = self.draw(renderer, shape, camera, marks, &lines(1.0)).bgra;
        let mut frame = self.draw(renderer, shape, camera, marks, &lines(0.0));
        // The lines are drawn over their backdrop: on black they give what
        // they add, and white minus black is how much of the backdrop
        // still shows through.
        for ((out, w), u) in frame.bgra.iter_mut().zip(&white).zip(&under.bgra) {
            let through = f32::from(w.saturating_sub(*out)) / 255.0;
            *out = (f32::from(*out) + f32::from(*u) * through).round().min(255.0) as u8;
        }
        frame
    }

    /// The lines an inserted loop through an edge would add.
    pub fn loop_lines(&self, edge: u32, fraction: f32) -> Vec<[V3; 2]> {
        let lines = ops::loop_lines(self.mesh(), bhippi_geom::EdgeId(edge), f64::from(fraction));
        lines.into_iter().map(|l| l.map(|p| p.map(|c| c as f32))).collect()
    }

    // ----- G4.22 cutting tools: what a cut would add, in the view's space -----

    /// The lines `count` loops through an edge would add, slid by `slide`.
    pub fn loop_cuts_lines(&self, edge: u32, count: u32, slide: f32) -> Vec<[V3; 2]> {
        let edge = bhippi_geom::EdgeId(edge);
        let lines = bhippi_geom::cut::loop_cuts_lines(self.mesh(), edge, count, f64::from(slide));
        lines.into_iter().map(|l| l.map(|p| p.map(|c| c as f32))).collect()
    }

    /// The lines a knife along `points`, seen along `view`, would add.
    pub fn knife_lines(&self, points: &[V3], view: V3, through: bool) -> Vec<[V3; 2]> {
        let points: Vec<_> = points.iter().map(|p| p.map(f64::from)).collect();
        let view = view.map(f64::from);
        let lines = bhippi_geom::cut::knife_lines(self.mesh(), &points, view, through);
        lines.into_iter().map(|l| l.map(|p| p.map(|c| c as f32))).collect()
    }
}

/// Ids as a command list has them.
pub fn listed(ids: &Ids) -> String {
    let ids: Vec<String> = ids.iter().map(u32::to_string).collect();
    format!("[{}]", ids.join(", "))
}

/// What is chosen once a command has run. Most commands number the mesh
/// afresh, in the old order with what is new at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Nothing,
    /// The command keeps every id.
    Same,
    /// The same faces, found by their place in the order.
    Faces,
    /// The faces it made; this many old ones went.
    NewFaces(usize),
    /// The edges between points it made.
    NewEdges,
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
    /// Why the paint no longer fits ([`Studio::problems`] has the checks).
    pub problems: Vec<String>,
    /// The modifier stack, top first (G4.26).
    pub stack: Vec<geom::modifier::Layer>,
    /// Faces after the stack, when it has any on and works.
    pub result_faces: Option<usize>,
    /// Why the stack does not work.
    pub stack_problem: Option<String>,
    /// Why the paint shows on the cage only while the stack is on.
    pub paint_note: Option<String>,
}

/// When the two lists were written and how long they are.
pub type Stamp = [Option<(std::time::SystemTime, u64)>; 2];

/// One asset open in Model or Paint mode.
pub struct Studio {
    root: PathBuf,
    name: String,
    place: Place,
    tools: AssetTools,
    /// Of the asset as last drawn.
    model: Mutex<Option<Arc<Model>>>,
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
            model: Mutex::default(),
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

    /// Takes the last step of the mode's list back. Gives the lines that
    /// were taken, to run again when that is undone.
    pub fn undo(&self, paint: bool) -> Result<Vec<String>, EngineError> {
        let text = self.place.read(if paint { PAINT } else { MODEL })?.unwrap_or_default();
        // The first lines of the lists are their headers.
        let facts = self.facts()?;
        let have = if paint { facts.paint_steps } else { facts.model_steps };
        if have == 0 || steps(&text).next().is_none() {
            return Err(EngineError::new("nothing_to_undo", self.file(paint), "Nothing to undo."));
        }
        let back = |keep: usize| self.edit(paint, json!({ "commands": [], "keep_steps": keep }));
        let gone = match back(have - 1) {
            // That was the bake an unwrap brought along: both go.
            Err(e) if e.code == "no_bake" && have > 1 => back(have - 2).map(|()| 2)?,
            done => done.map(|()| 1)?,
        };
        let lines: Vec<&str> = steps(&text).collect();
        Ok(lines[lines.len().saturating_sub(gone)..].iter().map(|l| l.to_string()).collect())
    }

    /// Runs modelling commands in place of the last `back` steps (0: after
    /// them), all or none. `chosen` is what was chosen before those steps;
    /// gives what is chosen now.
    pub fn model_edit(
        &self,
        back: usize,
        commands: &[String],
        chosen: &Chosen,
        after: After,
    ) -> Result<Chosen, EngineError> {
        let old = self.asset()?;
        let have = old.as_ref().map_or(0, |a| a.history.applied());
        let back = back.min(have);
        let before = old.map(|a| {
            let mut history = a.history.clone();
            (0..back).for_each(|_| {
                history.undo();
            });
            history.mesh().clone()
        });
        let before = before.unwrap_or_default();
        self.edit(false, json!({ "commands": commands, "keep_steps": have - back }))?;
        let Some(asset) = self.asset()? else { return Ok(Chosen::default()) };
        let mesh = &asset.mesh;
        Ok(match after {
            After::Nothing => Chosen::default(),
            After::Same => {
                let mut same = chosen.clone();
                same.keep(mesh);
                same
            }
            After::Faces => {
                let now: Vec<u32> = mesh.faces().map(|f| f.0).collect();
                let places =
                    before.faces().enumerate().filter(|(_, f)| chosen.faces.contains(&f.0));
                Chosen::one(Kind::Face, places.filter_map(|(i, _)| now.get(i).copied()))
            }
            After::NewFaces(gone) => {
                let old = before.face_count().saturating_sub(gone);
                Chosen::one(Kind::Face, mesh.faces().skip(old).map(|f| f.0))
            }
            After::NewEdges => {
                let new: Ids = mesh.vertices().skip(before.vertex_count()).map(|v| v.0).collect();
                let ends = mesh.edges().filter(|e| {
                    let (a, b) = mesh.edge_vertices(*e);
                    new.contains(&a.0) && new.contains(&b.0)
                });
                Chosen::one(Kind::Edge, ends.map(|e| e.0))
            }
        })
    }

    /// Adds one of [`SOLIDS`], clear of what is there, and chooses it.
    pub fn add(&self, solid: &str) -> Result<Chosen, EngineError> {
        let slots = self.asset()?.map_or(0, |a| a.history.mesh().vertex_slots());
        let lines = solid_lines(solid, self.free_place()?, slots).ok_or_else(|| {
            EngineError::new("bad_argument", solid, "There is no solid of this name.")
        })?;
        self.model_edit(0, &lines, &Chosen::default(), After::NewFaces(0))
    }

    /// The asset ready to draw; `None` while it has no faces.
    pub fn model(&self) -> Result<Option<Arc<Model>>, EngineError> {
        let Some(asset) = self.asset()?.filter(|a| a.mesh.face_count() > 0) else {
            return Ok(None);
        };
        let mut last = self.model.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(m) = last.as_ref().filter(|m| Arc::ptr_eq(&m.asset, &asset)) {
            return Ok(Some(m.clone()));
        }
        let geometry = Geometry::new(&asset.mesh, asset.set().map(|s| s.0));
        // The paint follows the result where the stack keeps faces' identity.
        let carried = asset.shown_set().map(|s| s.0);
        let result = asset.result.as_ref().map(|m| Arc::new(Geometry::new(m, carried)));
        let model = Arc::new(Model { asset, geometry, result });
        *last = Some(model.clone());
        Ok(Some(model))
    }

    /// What the checks find: holes, parts poking into each other and so on.
    /// They replay the whole list, so this is for when the hand rests.
    pub fn problems(&self) -> Result<Vec<String>, EngineError> {
        let Some(asset) = self.asset()? else { return Ok(Vec::new()) };
        let found = asset.history.checks(&bhippi_geom::check::Budget::default());
        Ok(found.iter().map(ToString::to_string).collect())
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
            stack: asset.history.mesh().modifiers.clone(),
            result_faces: asset.result.as_ref().map(Mesh::face_count),
            stack_problem: asset.stack_problem.clone(),
            paint_note: asset.paint_note(),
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

    // ------------------------------------------------ the modifier stack

    /// What a stack that is not written yet makes of the model: for values
    /// being dragged. `None` when nothing in it is on; an error in words.
    pub fn preview(&self, layers: &[geom::modifier::Layer]) -> Result<Preview, EngineError> {
        let Some(asset) = self.asset()? else { return Ok(Preview::default()) };
        let dir = self.place.path("").parent().map(Path::to_path_buf);
        let (mesh, problem) =
            crate::asset_tools::stack_result(dir.as_deref(), asset.history.mesh(), layers);
        Ok(Preview {
            faces: mesh.as_ref().map(Mesh::face_count),
            geometry: mesh.map(|m| Arc::new(Geometry::new(&m, None))),
            problem,
        })
    }

    /// Makes modifier `at` part of the mesh. Boolean and shrinkwrap read
    /// another model, which a list cannot, so their result is written
    /// out whole.
    pub fn apply_modifier(&self, at: usize) -> Result<(), EngineError> {
        let asset = self.asset()?.ok_or_else(|| self.no_mesh())?;
        let mesh = asset.history.mesh();
        let layer = mesh.modifiers.get(at).ok_or_else(|| {
            EngineError::new("missing_modifier", self.file(false), "There is no such modifier.")
        })?;
        if layer.modifier.object().is_none() {
            return self.run(false, &[format!("modifier_apply at={at}")]);
        }
        let dir = self.place.path("").parent().map(Path::to_path_buf);
        let objects = crate::asset_tools::stack_objects(
            dir.as_deref(),
            &[geom::modifier::Layer { modifier: layer.modifier.clone(), on: true }],
        );
        let out = layer.modifier.apply(mesh, &objects).map_err(|e| {
            EngineError::new(e.code, self.file(false), e.message.clone())
                .fix("Change the modifier's values, or the other model.")
        })?;
        let shape = geom::Command::Stack(geom::stack_ops::StackOp::SetShape(
            geom::stack_ops::Part::of(&out),
        ));
        self.run(false, &[shape.to_string(), format!("modifier_remove at={at}")])
    }

    fn no_mesh(&self) -> EngineError {
        EngineError::new("no_mesh", self.file(false), "There is no model yet.")
    }

    /// Moves faces into new model assets: the chosen ones (in view ids,
    /// which are the list's), or with none chosen every loose part but the
    /// first. Gives the new assets' names.
    pub fn separate(&self, faces: &[u32]) -> Result<Vec<String>, EngineError> {
        let asset = self.asset()?.ok_or_else(|| self.no_mesh())?;
        let mesh = asset.history.mesh();
        let all: Vec<geom::FaceId> = mesh.faces().collect();
        let groups: Vec<Vec<geom::FaceId>> = if faces.is_empty() {
            loose_parts(mesh).into_iter().skip(1).collect()
        } else {
            let chosen: Vec<geom::FaceId> =
                all.iter().copied().filter(|f| faces.contains(&f.0)).collect();
            if chosen.is_empty() { Vec::new() } else { vec![chosen] }
        };
        if groups.is_empty() {
            return Err(EngineError::new(
                "nothing_to_separate",
                self.file(false),
                "Choose faces to move out, or have more than one loose part.",
            ));
        }
        let moving: std::collections::HashSet<u32> = groups.iter().flatten().map(|f| f.0).collect();
        let rest: Vec<geom::FaceId> =
            all.iter().copied().filter(|f| !moving.contains(&f.0)).collect();
        if rest.is_empty() {
            return Err(EngineError::new(
                "nothing_left",
                self.file(false),
                "Separating every face would leave this model empty.",
            )
            .fix("Choose fewer faces."));
        }
        let mut taken = assets(&self.root);
        let mut names = Vec::new();
        for group in &groups {
            let name = (1..)
                .map(|i| {
                    if i == 1 {
                        format!("{}-part", self.name)
                    } else {
                        format!("{}-part-{i}", self.name)
                    }
                })
                .find(|n| !taken.contains(n))
                .expect("a free name");
            let part = geom::stack_ops::Part::of_faces(mesh, group);
            let line = geom::Command::Stack(geom::stack_ops::StackOp::AddPart(part)).to_string();
            Studio::open(&self.root, &name)?.run(false, &[line])?;
            taken.push(name.clone());
            names.push(name);
        }
        let kept = geom::stack_ops::Part::of_faces(mesh, &rest);
        let line = geom::Command::Stack(geom::stack_ops::StackOp::SetShape(kept)).to_string();
        self.run(false, &[line])?;
        Ok(names)
    }

    /// Brings another model asset's mesh (without its stack) into this one.
    pub fn join(&self, other: &str) -> Result<(), EngineError> {
        if other == self.name {
            return Err(EngineError::new("bad_argument", other, "A model cannot join itself."));
        }
        let them = Studio::open(&self.root, other)?;
        let asset =
            them.asset()?.filter(|a| a.history.mesh().face_count() > 0).ok_or_else(|| {
                EngineError::new("no_mesh", them.file(false), "That model has no faces.")
            })?;
        let part = geom::stack_ops::Part::of(asset.history.mesh());
        let line = geom::Command::Stack(geom::stack_ops::StackOp::AddPart(part)).to_string();
        self.run(false, &[line])
    }

    /// Where a new solid a metre wide stands clear of the asset: in the
    /// middle of an empty one, else to its right.
    pub fn free_place(&self) -> Result<f32, EngineError> {
        let Some(asset) = self.asset()? else { return Ok(0.0) };
        let xs = asset.mesh.vertices().filter_map(|v| asset.mesh.position(v)).map(|p| p[0]);
        let right = xs.fold(f32::MIN, f32::max);
        Ok(if right == f32::MIN { 0.0 } else { ((right + 0.7) * 100.0).round() / 100.0 })
    }
}

/// A stack worked out before it is written.
#[derive(Clone, Default)]
pub struct Preview {
    pub geometry: Option<Arc<Geometry>>,
    pub faces: Option<usize>,
    pub problem: Option<String>,
}

/// The faces of each part that touches no other, the first-made first.
pub fn loose_parts(mesh: &Mesh) -> Vec<Vec<geom::FaceId>> {
    let faces: Vec<geom::FaceId> = mesh.faces().collect();
    let mut owner = vec![usize::MAX; mesh.vertex_slots()];
    let mut parent: Vec<usize> = (0..faces.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (i, &f) in faces.iter().enumerate() {
        for v in mesh.face_vertices(f) {
            match owner[v.index()] {
                usize::MAX => owner[v.index()] = i,
                j => {
                    let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
    }
    let mut groups: Vec<(usize, Vec<geom::FaceId>)> = Vec::new();
    for (i, &f) in faces.iter().enumerate() {
        let r = root(&mut parent, i);
        match groups.iter_mut().find(|(g, _)| *g == r) {
            Some((_, list)) => list.push(f),
            None => groups.push((r, vec![f])),
        }
    }
    groups.into_iter().map(|(_, g)| g).collect()
}

/// What can be added, by name.
pub const SOLIDS: [&str; 11] = [
    "cube", "sphere", "cylinder", "cone", "torus", "plane", "disc", "pyramid", "prism", "pipe",
    "helix",
];

/// The commands that add a solid about a metre large, standing on the
/// ground at `x`. `slots` is the number its first new vertex gets.
fn solid_lines(what: &str, x: f32, slots: usize) -> Option<Vec<String>> {
    let one = |line: String| Some(vec![line]);
    match what {
        "cube" => one(format!("box position=[{x}, 0, 0.5] size=[1, 1, 1]")),
        "sphere" => one(format!("sphere position=[{x}, 0, 0.5] radius=0.5 segments=24 rings=12")),
        "cylinder" => {
            one(format!("cylinder position=[{x}, 0, 0.5] radius=0.5 depth=1 segments=32"))
        }
        "cone" => one(format!("cone position=[{x}, 0, 0.5] radius=0.5 depth=1 segments=32")),
        "torus" => one(format!(
            "torus position=[{x}, 0, 0.12] radius=0.38 tube=0.12 segments=32 tube_segments=12"
        )),
        "plane" => one(format!("plane position=[{x}, 0, 0] size=1")),
        "disc" => one(format!("lathe position=[{x}, 0, 0] outline=[0.5, 0, 0, 0] segments=32")),
        "pyramid" => one(format!("cone position=[{x}, 0, 0.5] radius=0.5 depth=1 segments=4")),
        "prism" => one(format!("cylinder position=[{x}, 0, 0.5] radius=0.5 depth=1 segments=3")),
        "pipe" => {
            let segments = 32;
            let ids: Vec<usize> = (slots..slots + 5 * segments).collect();
            let wall = "[0.35, 0, 0.5, 0, 0.5, 1, 0.35, 1, 0.35, 0]";
            Some(vec![
                format!("lathe position=[{x}, 0, 0] outline={wall} segments={segments}"),
                // The outline ends where it began.
                format!("merge_near vertices={ids:?} distance=0.0001"),
            ])
        }
        "helix" => {
            let path: Vec<f32> = (0..=72)
                .flat_map(|i| {
                    let (s, c) = (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
                    [x + 0.4 * c, 0.4 * s, 0.1 + i as f32 / 72.0 * 0.8]
                })
                .map(|v| (v * 1e4).round() / 1e4)
                .collect();
            one(format!("pipe path={path:?} radius=0.08 segments=10"))
        }
        _ => None,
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

    /// The asset from above or the side, and its picture.
    fn look(s: &Studio, pitch: f32) -> Option<(Arc<Model>, Frame)> {
        let model = s.model().unwrap()?;
        let mut eye = Eye::new(Side::Persp);
        eye.pitch = pitch;
        let size = [96.0, 96.0];
        eye.frame(model.geometry.lo, model.geometry.hi, size);
        let rest = model.geometry.rest.clone();
        let frame = model.draw(
            &mut Renderer::default(),
            &rest,
            &eye.camera(size),
            &Marks::default(),
            &Style { edges: false, ..Style::default() },
        );
        Some((model, frame))
    }

    /// C23, Model mode: look from above, pick the top face where it is
    /// seen, extrude it; the list on disk is what an agent would write.
    #[test]
    fn a_face_is_picked_in_the_view_and_extruded() {
        let d = dir("model");
        let s = Studio::open(&d.0, "block").unwrap();
        assert!(look(&s, 20.0).is_none());
        assert_eq!(s.facts().unwrap(), Facts::default());
        assert_eq!(s.free_place().unwrap(), 0.0);
        let cube = s.add("cube").unwrap();
        assert_eq!(cube.faces.len(), 6, "what was added is chosen");
        let (model, above) = look(&s, 89.0).unwrap();
        let top = above.face_at(48.0, 48.0).expect("the top is in the middle");
        assert_eq!(above.face_at(1.0, 1.0), None);
        assert_eq!(above.face_at(150.0, 48.0), None);
        let top = Chosen::one(Kind::Face, [top]);
        assert_eq!(top.perimeter(model.mesh()).len(), 4);
        assert_eq!(top.parts(model.mesh()).len(), 6);
        assert_eq!(s.free_place().unwrap(), 1.2);

        let out = |d: f32| [format!("extrude faces={} distance={d}", listed(&top.faces))];
        let after = s.model_edit(0, &out(0.5), &top, After::Faces).unwrap();
        let facts = s.facts().unwrap();
        assert_eq!((facts.model_steps, facts.faces), (2, 10));
        assert!((facts.size_m[1] - 1.5).abs() < 1e-5, "{:?}", facts.size_m);
        assert!(s.problems().unwrap().is_empty(), "{:?}", s.problems());
        let (_, above) = look(&s, 89.0).unwrap();
        assert_eq!(after.faces.first().copied(), above.face_at(48.0, 48.0), "still chosen");
        // Put right afterwards: the last step is another one, not one more.
        let again = s.model_edit(1, &out(0.25), &top, After::Faces).unwrap();
        assert_eq!(again, after);
        let facts = s.facts().unwrap();
        assert_eq!(facts.model_steps, 2);
        assert!((facts.size_m[1] - 1.25).abs() < 1e-5, "{:?}", facts.size_m);
        let list = std::fs::read_to_string(d.0.join("assets/models/block.model.txt")).unwrap();
        assert!(list.contains("extrude"), "{list}");
        assert_eq!(assets(&d.0), ["block"]);

        // Opened afresh, as after a restart, and taken back step by step.
        let s = Studio::open(&d.0, "block").unwrap();
        let taken = s.undo(false).unwrap();
        assert_eq!(s.facts().unwrap().faces, 6);
        s.run(false, &taken).unwrap();
        assert_eq!(s.facts().unwrap().faces, 10, "redone");
        s.undo(false).unwrap();
        s.undo(false).unwrap();
        assert_eq!(s.undo(false).unwrap_err().code, "nothing_to_undo");
        // A refused command changes nothing.
        s.run(false, &one("cube position=[0, 0, 0.5] size=1")).unwrap();
        assert!(s.run(false, &one("extrude faces=[99] distance=1")).is_err());
        assert_eq!(s.facts().unwrap().model_steps, 1);
    }

    /// G4.26: the modifier stack is saved with the model, replays after a
    /// restart, shows its result while the cage stays what a click picks,
    /// and is applied, separated and joined through the same lists.
    #[test]
    fn the_modifier_stack_is_saved_replayed_and_applied() {
        use geom::modifier::{Layer, Modifier};
        let d = dir("stack");
        let s = Studio::open(&d.0, "block").unwrap();
        s.add("cube").unwrap();
        s.run(false, &one("modifier_subdivision at=0 levels=2")).unwrap();
        s.run(false, &one("modifier_bevel at=1 width=0.05")).unwrap();
        s.run(false, &one("modifier_switch at=1 on=0")).unwrap();
        let facts = s.facts().unwrap();
        assert_eq!(facts.faces, 6, "the cage is unchanged");
        assert_eq!(facts.result_faces, Some(96));
        assert_eq!(
            facts.stack,
            [
                Layer { modifier: Modifier::Subdivision { levels: 2 }, on: true },
                Layer { modifier: Modifier::Bevel { width: 0.05 }, on: false },
            ]
        );
        // As after a restart: the list on disk gives the same stack.
        let list = std::fs::read_to_string(d.0.join("assets/models/block.model.txt")).unwrap();
        assert!(list.contains("modifier_subdivision at=0 levels=2"), "{list}");
        let again = Studio::open(&d.0, "block").unwrap();
        assert_eq!(again.facts().unwrap(), facts);
        // The game gets the result.
        let read = bhippi_formats::read(&d.0.join("assets/models/block.glb")).unwrap();
        let tris: usize = read.meshes.iter().map(|m| m.indices.len() / 3).sum();
        assert_eq!(tris, 192, "96 quads");

        // Drawn: the result in the picture, the cage's faces under a click.
        let model = again.model().unwrap().unwrap();
        let result = model.result.clone().expect("a result");
        let mut eye = Eye::new(Side::Persp);
        eye.pitch = 89.0;
        let size = [96.0, 96.0];
        eye.frame(model.geometry.lo, model.geometry.hi, size);
        let (camera, style) = (eye.camera(size), Style::default());
        let shape = model.geometry.rest.clone();
        let mut r = Renderer::default();
        let over = model.draw_over(&mut r, &result, &shape, &camera, &Marks::default(), &style);
        let cage = model.draw(&mut r, &shape, &camera, &Marks::default(), &style);
        let top = cage.face_at(48.0, 48.0).expect("the top");
        assert_eq!(over.face_at(48.0, 48.0), Some(top));
        assert!(model.mesh().faces().any(|f| f.0 == top));
        assert_ne!(over.bgra, cage.bgra, "the picture shows the rounded result");

        // A value being dragged: worked out, not written.
        let draft = [Layer { modifier: Modifier::Subdivision { levels: 1 }, on: true }];
        assert_eq!(again.preview(&draft).unwrap().faces, Some(24));
        let bad = [Layer { modifier: Modifier::Decimate { ratio: 0.0 }, on: true }];
        assert!(again.preview(&bad).unwrap().problem.is_some());
        assert_eq!(again.facts().unwrap().model_steps, 4);

        // Apply the subdivision: the cage takes it, the bevel stays.
        again.apply_modifier(0).unwrap();
        let facts = again.facts().unwrap();
        assert_eq!((facts.faces, facts.stack.len()), (96, 1));
        assert_eq!(facts.result_faces, None, "the bevel left is off");

        // A boolean reads another model; applying writes its result whole.
        let other = Studio::open(&d.0, "other").unwrap();
        other.run(false, &one("box position=[0.5, 0, 0.5] size=[1, 1, 1]")).unwrap();
        let s = Studio::open(&d.0, "solid").unwrap();
        s.run(false, &one("box position=[0, 0, 0.5] size=[1, 1, 1]")).unwrap();
        s.run(false, &one("modifier_boolean at=0 op=union object=other")).unwrap();
        let facts = s.facts().unwrap();
        assert!(facts.stack_problem.is_none(), "{:?}", facts.stack_problem);
        assert!(facts.result_faces.is_some());
        s.apply_modifier(0).unwrap();
        let mesh = s.model().unwrap().unwrap().mesh().clone();
        assert!((mesh.volume() - 1.5).abs() < 0.01, "{}", mesh.volume());
        assert!(s.facts().unwrap().stack.is_empty());
        let list = std::fs::read_to_string(d.0.join("assets/models/solid.model.txt")).unwrap();
        assert!(list.contains("set_shape"), "{list}");

        // Join brings the other model in; separate takes loose parts out.
        let s = Studio::open(&d.0, "pair").unwrap();
        s.run(false, &one("box position=[-2, 0, 0.5] size=[1, 1, 1]")).unwrap();
        s.join("other").unwrap();
        assert_eq!(s.facts().unwrap().faces, 12);
        assert_eq!(s.join("pair").unwrap_err().code, "bad_argument");
        let names = s.separate(&[]).unwrap();
        assert_eq!(names, ["pair-part"]);
        assert_eq!(s.facts().unwrap().faces, 6);
        assert_eq!(Studio::open(&d.0, "pair-part").unwrap().facts().unwrap().faces, 6);
        assert_eq!(s.separate(&[]).unwrap_err().code, "nothing_to_separate");
        // Chosen faces go too, and the rest stays.
        let top: Vec<u32> =
            s.model().unwrap().unwrap().mesh().faces().take(1).map(|f| f.0).collect();
        assert_eq!(s.separate(&top).unwrap(), ["pair-part-2"]);
        assert_eq!(s.facts().unwrap().faces, 5);
    }

    /// Each solid is about a metre, sound, and beside what is there.
    #[test]
    fn every_solid_stands_beside_the_last() {
        let d = dir("solids");
        let s = Studio::open(&d.0, "row").unwrap();
        let mut faces = 0;
        for solid in SOLIDS {
            let new = s.add(solid).unwrap_or_else(|e| panic!("{solid}: {e:?}"));
            let facts = s.facts().unwrap();
            assert_eq!(new.faces.len(), facts.faces - faces, "{solid}");
            faces = facts.faces;
            let model = s.model().unwrap().unwrap();
            let mesh = model.mesh();
            assert_eq!(mesh.validate(), Vec::<String>::new(), "{solid}");
            let flat = ["plane", "disc"].contains(&solid);
            assert_eq!(select::borders(mesh, &new).is_empty(), !flat, "{solid}");
            // Seen from outside, and from above when it is flat.
            let up: f64 =
                new.faces.iter().map(|f| mesh.face_area_normal(bhippi_geom::FaceId(*f))[1]).sum();
            assert!(!flat || up > 0.5, "{solid} faces down");
        }
        assert!(s.model().unwrap().unwrap().mesh().volume() > 1.0);
        assert!(s.add("teapot").is_err());
        let found = s.problems().unwrap();
        assert!(!found.iter().any(|p| p.contains("poke")), "{found:?}");
    }

    /// What is dragged on screen is what the command then does.
    #[test]
    fn a_drag_and_its_command_agree() {
        let d = dir("drag");
        let s = Studio::open(&d.0, "block").unwrap();
        s.add("cube").unwrap();
        let model = s.model().unwrap().unwrap();
        let points = Chosen::one(Kind::Face, [2]).points(model.mesh());
        let by = [0.25, 0.5, -1.0];
        let drag = Deform {
            vertices: Arc::new(points.iter().copied().collect()),
            to: [0, 1, 2].map(|k| {
                let mut row = [0.0; 4];
                (row[k], row[3]) = (1.0, by[k]);
                row
            }),
            weights: None,
        };
        let shown = model.geometry.shape(&[drag]);
        let line = format!("move_points vertices={} by={:?}", listed(&points), modelling(by));
        let chosen = Chosen::one(Kind::Face, [2]);
        assert_eq!(s.model_edit(0, &[line], &chosen, After::Same).unwrap(), chosen);
        let now = s.model().unwrap().unwrap();
        for v in now.mesh().vertices() {
            let (a, b) = (shown.pos[v.index()], now.mesh().position(v).unwrap());
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-5), "{a:?} {b:?}");
        }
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
        let mid = |s: &Studio| {
            let at = (56 * 96 + 48) * 4;
            let (_, frame) = look(s, 25.0).unwrap();
            [frame.bgra[at + 2], frame.bgra[at + 1], frame.bgra[at]]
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
