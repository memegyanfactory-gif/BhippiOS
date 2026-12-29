//! The tools agents make 3D assets with (engine plan §6.1, G3.14):
//! `model_run` (a list of mesh commands), `paint_run` (a list of texturing
//! commands), `asset_inspect` (numbers, faces and the asset gate) and
//! `asset_render` (one view or a turnaround). They need no game.
//!
//! An asset is three files next to each other: `chair.model.txt` (the mesh
//! commands), `chair.paint.txt` (the texturing commands) and `chair.glb`,
//! made from the two again after every change. The lists are the asset:
//! every step stays editable.
//!
//! Modelling is Z up with the front towards -Y; the `.glb` and all pictures
//! are Y up, as glTF and the engine want it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bhippi_engine::viewer::{View, Viewer};
use bhippi_engine::world::EngineError;
use bhippi_formats::Model;
use bhippi_formats::glb::{GlbAsset, GlbMaps};
use bhippi_geom::carry::Trace;
use bhippi_geom::check::{Budget, Finding};
use bhippi_geom::{Command, CommandError, FaceId, History, Mesh};
use bhippi_mcp::rpc::{ToolOutput, tool_def as tool};
use bhippi_texture::export::{ExportPreset, maps, png_bytes};
use bhippi_texture::preview::{PreviewOptions, preview};
use bhippi_texture::surface::surface;
use bhippi_texture::{Channel, TextureDoc, TextureSet, UvMap};
use image::{Rgba, RgbaImage, imageops};
use serde_json::{Value, json};

use crate::agent::{inside, need_str, ok};
use crate::asset_gate::{Expect, check_asset};
use crate::base_mesh::BASE;
use crate::character_tools::pose_of;

pub(crate) const MODEL: &str = ".model.txt";
pub(crate) const PAINT: &str = ".paint.txt";
/// The line of a paint list that keeps the texture size.
const RESOLUTION: &str = "# resolution ";
/// Edges sharper than this shade hard (the bake's default too).
const SMOOTH: f32 = 40.0;
/// Most faces one answer lists.
const FACES: usize = 60;
/// Most problems one answer lists.
const FINDINGS: usize = 12;

/// Every view by name: turned this many degrees from the front, and lifted.
const VIEWS: [(&str, f32, f32); 7] = [
    ("three_quarter", 35.0, 22.0),
    ("front", 0.0, 0.0),
    ("right", 90.0, 0.0),
    ("back", 180.0, 0.0),
    ("left", 270.0, 0.0),
    ("top", 0.0, 89.0),
    ("bottom", 0.0, -89.0),
];
/// The name of a view given in degrees.
const ANGLE: &str = "angle";
/// Straight views are drawn flat, as reference sheets are.
fn flat(view: &str) -> bool {
    view != VIEWS[0].0 && view != ANGLE
}
/// Most pictures on one sheet of poses.
const PANELS: usize = 12;
const TURNAROUND: [&str; 4] = ["front", "right", "back", "left"];

pub(crate) fn definitions() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let lines = json!({ "type": "array", "items": { "type": "string" }, "description": "One command each: \"box position=[0, 0, 0.45] size=[0.5, 0.5, 0.05]\"" });
    let keep = json!({ "type": "integer", "description": "First go back to this many steps (0 starts over), then run the commands" });
    let dry =
        json!({ "type": "boolean", "description": "Report what would change, write nothing" });
    vec![
        tool(
            "model_run",
            "Models a 3D asset with a list of mesh commands (boxes, pipes, lathes, extrude, bevel, cuts, …): all run or none. Makes the file if missing, writes the .glb beside it, returns what changed, the mesh checks and a picture. Read engine_docs `modelling` first.",
            json!({ "file": s("assets/models/chair.model.txt"), "commands": lines, "keep_steps": keep, "dry_run": dry }),
            &["file"],
        ),
        tool(
            "paint_run",
            "Textures an asset made with model_run: UVs, bakes, layers, smart masks and materials as a list of commands, all or none. Writes the maps into the .glb, returns the UV numbers and a picture. Read engine_docs `texturing` first.",
            json!({
                "file": s("assets/models/chair.paint.txt"), "commands": lines, "keep_steps": keep, "dry_run": dry,
                "resolution": { "type": "integer", "description": "Texture size, 64 to 4096 (1024)" },
                "export": s("Also write the maps as files for: bhippi, unreal, unity, godot, gltf"),
                "export_to": s("The folder for them"),
            }),
            &["file"],
        ),
        tool(
            "asset_inspect",
            "Measures any 3D file (glb, gltf, fbx, obj, usd, blend, …): size, counts, textures, a picture, and the asset gate item by item (holes, flipped faces, scale, pivot, UVs, textures, budget). For a model_run asset, `faces` lists face, edge and vertex ids to use in commands.",
            json!({
                "file": s("The 3D file or .model.txt"),
                "faces": s("List faces: all, or those facing +x -x +y -y +z -z (Z up)"),
            }),
            &["file"],
        ),
        tool(
            "asset_render",
            "Pictures of a 3D file: `view` (three_quarter, front, right, back, left, top, bottom), or `turnaround` for front, right, back and left side by side at one scale, ready for picture_compare with panels: 4.",
            json!({
                "file": s("The 3D file or .model.txt"),
                "view": s("Default three_quarter"),
                "turnaround": { "type": "boolean" },
                "angle": { "type": "array", "items": { "type": "number" }, "description": "Instead of view: [turn, lift] in degrees, [35, 22]" },
                "pose": s("A clip at a time in seconds: \"walk 0.3\"; several, with commas, make a sheet"),
                "wireframe": { "type": "boolean" },
                "size": { "type": "integer", "description": "Pixels per view, 128 to 1024" },
                "save": s("Also write the picture here (.png)"),
            }),
            &["file"],
        ),
    ]
}

/// A command's error with the file it is about.
fn named(file: &str, e: CommandError) -> EngineError {
    EngineError::new(e.code, format!("{file}: {}", e.location), e.message)
        .suggest(e.did_you_mean)
        .fix(e.fix)
}

fn failed(file: &str, e: impl std::fmt::Display) -> EngineError {
    EngineError::new("write_failed", file, e.to_string())
}

/// The mesh turned from Z up to Y up. Ids stay.
fn upright(mesh: &Mesh) -> Mesh {
    let mut out = mesh.clone();
    for v in mesh.vertices() {
        if let Some([x, y, z]) = mesh.position(v) {
            // The vertex is live in the copy too, so this cannot fail.
            let _ = out.set_position(v, [x, z, 0.0 - y]);
        }
    }
    out
}

/// Where an asset's files are.
#[derive(Clone)]
pub(crate) struct Place {
    /// `assets/models/chair`, as the agent names it.
    shown: String,
    base: PathBuf,
}

impl Place {
    /// `None` when `file` is not one of an asset's files.
    pub(crate) fn of(root: &Path, file: &str) -> Result<Option<Self>, EngineError> {
        let stem = [MODEL, PAINT, ".glb"].iter().find_map(|s| file.strip_suffix(s));
        let Some(stem) = stem else { return Ok(None) };
        let place = Self { shown: stem.replace('\\', "/"), base: inside(root, stem)? };
        Ok(Some(place))
    }
    pub(crate) fn shown(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.shown)
    }
    pub(crate) fn path(&self, suffix: &str) -> PathBuf {
        let mut p = self.base.clone().into_os_string();
        p.push(suffix);
        p.into()
    }
    fn name(&self) -> &str {
        self.shown.rsplit('/').next().unwrap_or(&self.shown)
    }
    pub(crate) fn read(&self, suffix: &str) -> Result<Option<String>, EngineError> {
        match std::fs::read_to_string(self.path(suffix)) {
            Ok(t) => Ok(Some(t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(EngineError::new("read_failed", self.shown(suffix), e.to_string())),
        }
    }
}

/// An asset rebuilt from its lists.
pub(crate) struct Asset {
    /// The two lists it came from.
    text: (String, String),
    /// The mesh the list starts on (`base_mesh`); empty for most.
    base: String,
    pub(crate) history: History,
    /// Y up.
    pub(crate) mesh: Mesh,
    pub(crate) paint: Option<Paint>,
    /// Why the paint list no longer fits the mesh.
    pub(crate) problem: Option<EngineError>,
    /// The mesh after its switched-on modifiers (G4.26), Y up; `None`
    /// without any, or when the stack could not be worked out.
    pub(crate) result: Option<Mesh>,
    /// Why the stack could not be worked out.
    pub(crate) stack_problem: Option<String>,
    /// Where the result's faces came from on the cage, or the first
    /// modifier that rebuilds faces so the paint cannot follow.
    trace: Option<Result<Trace, &'static str>>,
    /// The paint's UVs carried onto the result's faces.
    carried: Option<UvMap>,
}

/// The meshes of the other models a stack reads (boolean, shrinkwrap),
/// Z up, by name: each with its own stack, but not the models that stack
/// reads in turn, so two models that read each other still open.
pub(crate) fn stack_objects(
    dir: Option<&Path>,
    layers: &[bhippi_geom::modifier::Layer],
) -> std::collections::HashMap<String, Mesh> {
    let mut out = std::collections::HashMap::new();
    let Some(dir) = dir else { return out };
    for name in layers.iter().filter(|l| l.on).filter_map(|l| l.modifier.object()) {
        if out.contains_key(name) || crate::studio::file_name(name).as_deref() != Some(name) {
            continue;
        }
        let read = |suffix: &str| std::fs::read_to_string(dir.join(format!("{name}{suffix}")));
        let Ok(text) = read(MODEL) else { continue };
        let base = read(BASE).ok().and_then(|b| Mesh::from_text(&b).ok()).unwrap_or_default();
        let Ok(history) = History::from_text(base, &text) else { continue };
        let mesh = history.mesh();
        let none = std::collections::HashMap::new();
        let shaped = bhippi_geom::modifier::evaluate_layers(mesh, &mesh.modifiers, &none);
        out.insert(name.to_string(), shaped.unwrap_or_else(|_| mesh.clone()));
    }
    out
}

/// The stack's result for a Z-up mesh, Y up, or why there is none.
pub(crate) fn stack_result(
    dir: Option<&Path>,
    mesh: &Mesh,
    layers: &[bhippi_geom::modifier::Layer],
) -> (Option<Mesh>, Option<String>) {
    let (m, problem, _) = stack_traced(dir, mesh, layers, false);
    (m, problem)
}

type Traced = Option<Result<Trace, &'static str>>;

/// [`stack_result`], with the trace of the result's faces onto the mesh's
/// when `trace` (for paint to follow).
fn stack_traced(
    dir: Option<&Path>,
    mesh: &Mesh,
    layers: &[bhippi_geom::modifier::Layer],
    trace: bool,
) -> (Option<Mesh>, Option<String>, Traced) {
    if !layers.iter().any(|l| l.on) || mesh.face_count() == 0 {
        return (None, None, None);
    }
    let objects = stack_objects(dir, layers);
    let found = match trace {
        true => {
            bhippi_geom::carry::evaluate_traced(mesh, layers, &objects).map(|(m, t)| (m, Some(t)))
        }
        false => bhippi_geom::modifier::evaluate_layers(mesh, layers, &objects).map(|m| (m, None)),
    };
    match found {
        Ok((m, t)) if m.face_count() > 0 => (Some(upright(&m)), None, t),
        Ok(_) => (None, Some("The modifiers leave no faces.".into()), None),
        Err(e) => (None, Some(e.to_string()), None),
    }
}

/// The cage's UVs on the result's faces: each corner where its weights put
/// it on the face it came from. Faces the paint leaves out stay out.
pub(crate) fn carry_uv(uv: &UvMap, trace: &Trace, result: &Mesh) -> UvMap {
    let slots = result.face_slots();
    let mut out = UvMap {
        corners: vec![None; slots],
        chart_of: vec![u32::MAX; slots],
        chart_count: uv.chart_count,
        texel_density: uv.texel_density,
        resolution: uv.resolution,
    };
    for (f, t) in result.faces().zip(trace) {
        let o = t.origin as usize;
        let Some(Some(from)) = uv.corners.get(o) else { continue };
        let corner = |w: &bhippi_geom::carry::Weights| {
            w.iter().fold([0.0f32; 2], |a, &(k, x)| {
                let c = from.get(k as usize).copied().unwrap_or_default();
                [a[0] + c[0] * x, a[1] + c[1] * x]
            })
        };
        out.corners[f.index()] = Some(t.corners.iter().map(corner).collect());
        out.chart_of[f.index()] = uv.chart_of.get(o).copied().unwrap_or(u32::MAX);
    }
    out
}

pub(crate) struct Paint {
    pub(crate) doc: TextureDoc,
    resolution: u32,
    /// `None` without UVs or layers.
    set: Option<TextureSet>,
}

impl Paint {
    fn read(mesh: &Mesh, text: &str) -> Result<Self, CommandError> {
        let mut doc = TextureDoc::new(mesh.clone());
        doc.run_text(text)?;
        Self::finish(doc, resolution_of(text))
    }
    fn finish(doc: TextureDoc, resolution: u32) -> Result<Self, CommandError> {
        let painted = doc.uv().is_some() && !doc.stack().layers.is_empty();
        let set = if painted { Some(doc.textures(resolution)?) } else { None };
        Ok(Self { doc, resolution, set })
    }
    fn to_text(&self) -> String {
        format!("{RESOLUTION}{}\n{}", self.resolution, self.doc.to_text())
    }
}

fn resolution_of(text: &str) -> u32 {
    text.lines()
        .find_map(|l| l.strip_prefix(RESOLUTION))
        .and_then(|n| n.trim().parse().ok())
        .filter(|n| (64..=4096).contains(n))
        .unwrap_or(1024)
}

/// The steps of a list: its lines that are commands.
pub(crate) fn steps(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
}

impl Asset {
    fn build(place: &Place, text: (String, String), base: String) -> Result<Self, EngineError> {
        let start = if base.is_empty() {
            Mesh::new()
        } else {
            Mesh::from_text(&base)
                .map_err(|e| EngineError::new("bad_base", place.shown(BASE), e.to_string()))?
        };
        let history = if text.0.is_empty() {
            History::new(start)
        } else {
            History::from_text(start, &text.0).map_err(|e| named(&place.shown(MODEL), e))?
        };
        Ok(Self::with(place, history, text, base))
    }

    /// The paint list run on the history's mesh; one that no longer fits is
    /// a problem to report, not a reason to lose the modelling.
    fn with(place: &Place, history: History, text: (String, String), base: String) -> Self {
        let mesh = upright(history.mesh());
        let (paint, problem) = match text.1.is_empty() || mesh.face_count() == 0 {
            true => (None, None),
            false => match Paint::read(&mesh, &text.1) {
                Ok(p) => (Some(p), None),
                Err(e) => (None, Some(named(&place.shown(PAINT), e))),
            },
        };
        let layers = &history.mesh().modifiers;
        let painted = paint.as_ref().is_some_and(|p| p.set.is_some());
        let (result, stack_problem, trace) =
            stack_traced(place.base.parent(), history.mesh(), layers, painted);
        let mut out = Self {
            text,
            base,
            history,
            mesh,
            paint,
            problem,
            result,
            stack_problem,
            trace,
            carried: None,
        };
        out.carry_paint();
        out
    }

    /// Puts the paint's UVs on the result, where its trace allows.
    fn carry_paint(&mut self) {
        self.carried = match (&self.result, &self.trace, self.set()) {
            (Some(r), Some(Ok(t)), Some((uv, _))) => Some(carry_uv(uv, t, r)),
            _ => None,
        };
    }

    /// Why the paint shows on the cage only, in words; `None` when it
    /// follows the stack's result (or there is no paint or no stack).
    pub(crate) fn paint_note(&self) -> Option<String> {
        if self.result.is_none() || self.set().is_none() || self.carried.is_some() {
            return None;
        }
        let who = match &self.trace {
            Some(Err(name)) => format!("The {name} modifier rebuilds the faces"),
            _ => "The stack could not be traced".to_string(),
        };
        Some(format!(
            "{who}, so the paint cannot follow it: the result and its .glb are plain clay \
             until the stack is applied."
        ))
    }

    /// What the game gets: the stack's result, or the mesh.
    pub(crate) fn shown(&self) -> &Mesh {
        self.result.as_ref().unwrap_or(&self.mesh)
    }

    /// The paint, on what is shown: carried onto the stack's result when
    /// every modifier keeps faces' identity; otherwise the result is clay
    /// until the stack is applied ([`Asset::paint_note`] says why).
    pub(crate) fn shown_set(&self) -> Option<(&UvMap, &TextureSet)> {
        match &self.result {
            None => self.set(),
            Some(_) => Some((self.carried.as_ref()?, self.set()?.1)),
        }
    }

    pub(crate) fn set(&self) -> Option<(&UvMap, &TextureSet)> {
        let p = self.paint.as_ref()?;
        Some((p.doc.uv()?, p.set.as_ref()?))
    }

    fn glb(&self, name: &str) -> Result<Vec<u8>, String> {
        let mut out = GlbAsset { name: name.into(), ..GlbAsset::default() };
        let rig = &self.mesh.rig;
        let shape = self.shown();
        let mut binding = bhippi_formats::glb::Binding::default();
        for b in rig.bones() {
            let [x, y, z] = b.head;
            binding.bones.push((b.name.clone(), b.parent, [x, z, -y]));
        }
        let painted = self.shown_set();
        let shapes = &rig.setup().shapes;
        binding.morphs = shapes.iter().map(|s| (s.name.clone(), s.value, Vec::new())).collect();
        let mut seen = std::collections::HashMap::new();
        for t in surface(shape, painted.map(|p| p.0), SMOOTH) {
            for k in 0..3 {
                let v = t.vertices[k];
                let key = (
                    (rig.weights(v).is_some() || !shapes.is_empty()).then_some(v),
                    t.pos[k].map(f32::to_bits),
                    t.normal[k].map(f32::to_bits),
                    t.uv[k].map(f32::to_bits),
                );
                let next = out.positions.len() as u32;
                let i = *seen.entry(key).or_insert(next);
                if i == next {
                    if let Some(row) = rig.weights(t.vertices[k]) {
                        let mut joints = [0; 4];
                        let mut weights = [0.; 4];
                        for (slot, &(id, w)) in row.iter().enumerate() {
                            joints[slot] = id as u16;
                            weights[slot] = w;
                        }
                        binding.joints.push(joints);
                        binding.weights.push(weights);
                    }
                    for (m, s) in binding.morphs.iter_mut().zip(shapes) {
                        // Shape keys are kept Z up, as the mesh is written.
                        let [x, y, z] = s.delta(v.0).unwrap_or_default();
                        m.2.push([x, z, -y]);
                    }
                    out.positions.push(t.pos[k]);
                    out.normals.push(t.normal[k]);
                    if painted.is_some() {
                        out.uvs.push(t.uv[k]);
                    }
                }
                out.indices.push(i);
            }
        }
        if let Some((_, set)) = painted {
            let m = maps(ExportPreset::Gltf);
            let png = |i: usize| png_bytes(set, &m[i]).map_err(|e| e.to_string());
            let any = |c: Channel, f: fn(f32) -> bool| set.get(c).data.iter().any(|v| f(*v));
            out.maps = Some(GlbMaps {
                base_color: png(0)?,
                orm: png(1)?,
                normal: png(2)?,
                emissive: if any(Channel::Emissive, |v| v > 0.0) { Some(png(3)?) } else { None },
                transparent: any(Channel::Opacity, |v| v < 0.995),
            });
        }
        bhippi_formats::glb::write_bound(&out, &binding)
    }

    /// One picture a view, side by side, all at one scale.
    fn picture(&self, views: &[Shot], size: u32, shades: [f32; 2]) -> RgbaImage {
        let plain;
        let (uv, set) = match self.shown_set() {
            Some(p) => p,
            None => {
                plain = plain_clay(self.shown());
                (&plain.0, &plain.1)
            }
        };
        let drawn = on_a_readable_backdrop(views, shades, |(name, yaw, pitch), shade| {
            let distance = if flat(name) { 60.0 } else { 4.0 };
            let o = PreviewOptions {
                size,
                yaw,
                pitch,
                smooth_angle: SMOOTH,
                distance,
                background: [shade; 3],
            };
            let p = preview(self.shown(), uv, set, &o);
            Ok::<_, std::convert::Infallible>(RgbaImage::from_fn(size, size, |x, y| {
                let c = p.get(x, y);
                Rgba([to8(c[0]), to8(c[1]), to8(c[2]), 255])
            }))
        });
        match drawn {
            Ok(sheet) => sheet,
            Err(never) => match never {},
        }
    }
}

type Shot = (&'static str, f32, f32);

/// The two backdrops, display-encoded.
const SHADES: [f32; 2] = [0.16, 0.62];
/// The library's pictures stand in one grid, so all have the same backdrop.
const LIBRARY: [f32; 2] = [0.34; 2];

/// Every view side by side, on the first backdrop, or on the second when
/// the asset is too much like the first to stand out from it.
fn on_a_readable_backdrop<E>(
    views: &[Shot],
    shades: [f32; 2],
    mut draw: impl FnMut(Shot, f32) -> Result<RgbaImage, E>,
) -> Result<RgbaImage, E> {
    let mut shade = shades[0];
    let mut out = Vec::with_capacity(views.len());
    for (i, &v) in views.iter().enumerate() {
        let mut img = draw(v, shade)?;
        if i == 0
            && shades[1] != shade
            && crate::picture::check(&img)
                .problems
                .iter()
                .any(|p| p.code == "blends_into_background")
        {
            shade = shades[1];
            img = draw(v, shade)?;
        }
        out.push(img);
    }
    Ok(row(out.into_iter()))
}

pub(crate) fn to8(v: f32) -> u8 {
    (v * 255.0).round() as u8
}

/// What a mesh without paint is drawn in.
pub(crate) fn plain_clay(mesh: &Mesh) -> (UvMap, TextureSet) {
    let mut grey = TextureSet::new(1);
    grey.get_mut(Channel::BaseColor).set(0, 0, &[0.66, 0.67, 0.7]);
    grey.get_mut(Channel::Roughness).set(0, 0, &[0.75]);
    (no_uvs(mesh), grey)
}

/// UVs that are all 0: for a mesh of one plain colour.
fn no_uvs(mesh: &Mesh) -> UvMap {
    let mut corners = vec![None; mesh.face_slots()];
    for f in mesh.faces() {
        corners[f.index()] = Some(vec![[0.0; 2]; mesh.face_vertices(f).count()]);
    }
    UvMap { corners, ..UvMap::default() }
}

/// Pictures of one size side by side, with no gap: `picture_compare` cuts
/// such a sheet into equal panels.
fn row(pictures: impl Iterator<Item = RgbaImage>) -> RgbaImage {
    let all: Vec<RgbaImage> = pictures.collect();
    let (w, h) = all.first().map_or((1, 1), RgbaImage::dimensions);
    let mut sheet = RgbaImage::new(w * all.len().max(1) as u32, h);
    for (i, p) in all.iter().enumerate() {
        imageops::replace(&mut sheet, p, i64::from(i as u32 * w), 0);
    }
    sheet
}

/// Any other 3D file, drawn by the engine's viewer.
fn draw_model(
    model: &Model,
    views: &[Shot],
    size: u32,
    wireframe: bool,
    shades: [f32; 2],
) -> Result<RgbaImage, String> {
    draw_with(&mut studio_viewer()?, model, views, size, wireframe, shades, None)
}

/// The views of every pose side by side.
fn draw_poses(
    model: &Model,
    poses: &[(usize, f32)],
    views: &[Shot],
    size: u32,
    wireframe: bool,
) -> Result<RgbaImage, String> {
    let mut viewer = studio_viewer()?;
    let sheets = poses
        .iter()
        .map(|p| draw_with(&mut viewer, model, views, size, wireframe, SHADES, Some(*p)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(row(sheets.into_iter()))
}

pub(crate) fn studio_viewer() -> Result<Viewer, String> {
    let mut viewer = Viewer::new()?;
    let studio = bhippi_engine::hdri::BUILT_IN[0].0;
    viewer.set_environment(&bhippi_engine::built_in_environment(studio)?);
    Ok(viewer)
}

fn draw_with(
    viewer: &mut Viewer,
    model: &Model,
    views: &[Shot],
    size: u32,
    wireframe: bool,
    shades: [f32; 2],
    pose: Option<(usize, f32)>,
) -> Result<RgbaImage, String> {
    let bounds = model.bounds().ok_or("the file has nothing to draw")?;
    viewer.set_model(model);
    on_a_readable_backdrop(views, shades, |(name, yaw, pitch), shade| {
        let mut view = View::framing(bounds, size, size);
        if flat(name) {
            view.fov = 3f32.to_radians();
            view.frame(bounds);
        }
        (view.yaw, view.pitch) = (yaw.to_radians(), pitch.to_radians());
        view.background = [bhippi_texture::preview::to_linear(shade); 3];
        view.true_material = model.is_textured();
        view.overlays.gizmo = false;
        view.overlays.wireframe = wireframe;
        view.pose = pose;
        let f = viewer.render(&view)?;
        let rgba: Vec<u8> =
            f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        RgbaImage::from_raw(f.width, f.height, rgba)
            .ok_or_else(|| "the picture came out damaged".to_string())
    })
}

/// The asset that two lists make; `name` goes into its `.glb`.
fn from_lists(
    name: &str,
    model: String,
    paint: String,
    base: String,
) -> Result<Asset, EngineError> {
    let place = Place { shown: name.into(), base: PathBuf::from(name) };
    let asset = Asset::build(&place, (model, paint), base)?;
    match asset.problem {
        Some(e) => Err(e),
        None => Ok(asset),
    }
}

/// The `.glb` that two lists make (on a base mesh), for the library.
pub(crate) fn glb_of(
    name: &str,
    model: String,
    paint: String,
    base: String,
) -> Result<Vec<u8>, EngineError> {
    from_lists(name, model, paint, base)?.glb(name).map_err(|e| failed(name, e))
}

/// The library's picture of what two lists make, drawn without a GPU.
#[cfg(test)]
pub(crate) fn picture_of(
    name: &str,
    model: String,
    paint: String,
    size: u32,
) -> Result<RgbaImage, EngineError> {
    Ok(from_lists(name, model, paint, String::new())?.picture(&VIEWS[..1], size, LIBRARY))
}

/// The library's picture of a model file.
pub(crate) fn thumbnail(file: &Path, size: u32) -> Result<RgbaImage, EngineError> {
    let shown = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let model = read(file, &shown)?;
    draw_model(&model, &VIEWS[..1], size, false, LIBRARY)
        .map_err(|e| EngineError::new("render_failed", shown, e))
}

pub(crate) fn png(img: &RgbaImage) -> Result<Vec<u8>, EngineError> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| failed("", e))?;
    Ok(out.into_inner())
}

/// Adds a picture and, under it, what it shows.
pub(crate) fn show(
    out: &mut ToolOutput,
    img: &RgbaImage,
    caption: String,
) -> Result<(), EngineError> {
    use base64::Engine as _;
    let data = base64::engine::general_purpose::STANDARD.encode(png(img)?);
    out.content.push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
    out.content.push(json!({ "type": "text", "text": caption }));
    Ok(())
}

fn round(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

/// The mesh in numbers, Z up as it is modelled.
fn mesh_facts(mesh: &Mesh) -> Value {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in mesh.vertices().filter_map(|v| mesh.position(v)) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if mesh.vertex_count() == 0 {
        (lo, hi) = ([0.0; 3], [0.0; 3]);
    }
    let triangles: usize =
        mesh.faces().map(|f| mesh.face_vertices(f).count().saturating_sub(2)).sum();
    json!({
        "size_m": ([0, 1, 2].map(|k| round(f64::from(hi[k] - lo[k])))),
        "lowest_z_m": round(f64::from(lo[2])),
        "vertices": mesh.vertex_count(), "edges": mesh.edge_count(), "faces": mesh.face_count(),
        "triangles": triangles, "parts": mesh.shell_count(), "closed": mesh.is_closed(),
    })
}

/// The modifier stack, for agents: each modifier with its place, and the
/// result's numbers (Z up, as modelled).
fn stack_report(report: &mut Value, asset: &Asset) {
    let layers = &asset.history.mesh().modifiers;
    if layers.is_empty() {
        return;
    }
    report["modifiers"] = json!(
        layers
            .iter()
            .enumerate()
            .map(|(i, l)| json!({ "at": i, "modifier": l.modifier.to_string(), "on": l.on }))
            .collect::<Vec<_>>()
    );
    if let Some(r) = &asset.result {
        // Y up back to Z up: only the numbers' axes change.
        let mut z_up = r.clone();
        for v in r.vertices() {
            if let Some([x, y, z]) = r.position(v) {
                let _ = z_up.set_position(v, [x, 0.0 - z, y]);
            }
        }
        report["result"] = mesh_facts(&z_up);
    }
    if let Some(p) = &asset.stack_problem {
        report["modifier_problem"] = json!(p);
    }
    if let Some(n) = asset.paint_note() {
        report["paint_note"] = json!(n);
    }
}

fn problems(found: &[Finding]) -> Value {
    let mut list: Vec<String> = found.iter().take(FINDINGS).map(Finding::to_string).collect();
    if found.len() > FINDINGS {
        list.push(format!("and {} more", found.len() - FINDINGS));
    }
    json!(list)
}

/// Faces with the ids commands take.
fn face_list(mesh: &Mesh, which: &str) -> Result<Value, EngineError> {
    let axis = match which {
        "all" => None,
        "+x" => Some([1.0, 0.0, 0.0]),
        "-x" => Some([-1.0, 0.0, 0.0]),
        "+y" => Some([0.0, 1.0, 0.0]),
        "-y" => Some([0.0, -1.0, 0.0]),
        "+z" => Some([0.0, 0.0, 1.0]),
        "-z" => Some([0.0, 0.0, -1.0]),
        other => {
            return Err(EngineError::new("bad_argument", "faces", format!("No side `{other}`."))
                .fix("Use all, +x, -x, +y, -y, +z or -z."));
        }
    };
    let picked: Vec<FaceId> = match axis {
        None => bhippi_geom::ops::all_faces(mesh),
        Some(d) => bhippi_geom::ops::faces_facing(mesh, d, 45f64.to_radians()),
    };
    let list: Vec<Value> = picked
        .iter()
        .take(FACES)
        .map(|&f| {
            let corners: Vec<_> = mesh.face_vertices(f).collect();
            let mut middle = [0f64; 3];
            for p in corners.iter().filter_map(|v| mesh.position(*v)) {
                for k in 0..3 {
                    middle[k] += f64::from(p[k]) / corners.len() as f64;
                }
            }
            json!({
                "face": f.0, "middle": middle.map(round),
                "normal": bhippi_geom::ops::face_normal(mesh, f).map(|c| (c * 100.0).round() / 100.0),
                "vertices": corners.iter().map(|v| v.0).collect::<Vec<_>>(),
                "edges": mesh.face_halfedges(f).map(|h| h.edge().0).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({ "total": picked.len(), "listed": list }))
}

/// The commands an agent gave, as text.
fn lines(args: &Value) -> Result<Vec<String>, EngineError> {
    let Some(list) = args.get("commands") else { return Ok(Vec::new()) };
    let bad = || {
        EngineError::new("bad_argument", "commands", "`commands` must be a list of text lines.")
            .fix("Write [\"cube position=[0, 0, 0.5] size=1\", …].")
    };
    let list = list.as_array().ok_or_else(bad)?;
    list.iter().map(|l| l.as_str().map(str::to_string).ok_or_else(bad)).collect()
}

/// How many steps to keep, of `have`.
fn keep(args: &Value, have: usize) -> Result<usize, EngineError> {
    let Some(v) = args.get("keep_steps").filter(|v| !v.is_null()) else { return Ok(have) };
    v.as_u64().map(|n| n as usize).filter(|n| *n <= have).ok_or_else(|| {
        EngineError::new("bad_argument", "keep_steps", format!("The list has {have} steps."))
            .fix(format!("Give a number from 0 to {have}."))
    })
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Set by the editor, which draws its own view (`studio`).
pub(crate) const NO_PICTURE: &str = "no_picture";

/// Draw what is in the `.glb` (`asset_review`), not what its lists make.
pub(crate) const FILE_ITSELF: &str = "file_itself";

/// The lock of one asset. The editor and the agents each have their own
/// tools; whoever changes an asset holds this from reading to writing, so
/// neither writes over what the other just did.
fn lock_of(base: &Path) -> Arc<Mutex<()>> {
    static LOCKS: Mutex<Vec<(PathBuf, Arc<Mutex<()>>)>> = Mutex::new(Vec::new());
    let mut locks = LOCKS.lock().unwrap_or_else(|e| e.into_inner());
    // Nobody waits for those only this list still has.
    locks.retain(|(_, l)| Arc::strong_count(l) > 1);
    if let Some((_, l)) = locks.iter().find(|(p, _)| p == base) {
        return l.clone();
    }
    let lock = Arc::new(Mutex::new(()));
    locks.push((base.to_path_buf(), lock.clone()));
    lock
}

/// Writes beside the file and puts it in place, so nobody reads half of it.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut half = path.as_os_str().to_os_string();
    half.push(".part");
    std::fs::write(&half, bytes)?;
    std::fs::rename(&half, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&half);
    })
}

/// The tools, with the last asset kept so a look after a change is quick.
#[derive(Default)]
pub(crate) struct AssetTools {
    last: Mutex<Option<(PathBuf, Arc<Asset>)>>,
}

impl AssetTools {
    pub(crate) fn call(
        &self,
        root: &Path,
        name: &str,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        let file = need_str(args, "file")?;
        let place = Place::of(root, file)?;
        let wants = match name {
            "model_run" => MODEL,
            "paint_run" => PAINT,
            "asset_inspect" => return self.inspect(root, file, place, args),
            _ => return self.render(root, file, place, args),
        };
        let place = place.filter(|_| !file.ends_with(".glb")).ok_or_else(|| {
            EngineError::new("bad_name", file, format!("This tool's file ends in {wants}."))
                .fix(format!("Use a name like assets/models/chair{wants}."))
        })?;
        let lock = lock_of(&place.base);
        let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
        if name == "model_run" { self.model(&place, args) } else { self.paint(&place, args) }
    }

    /// The asset as its files are now, or `None` when it has no mesh list.
    pub(crate) fn load(&self, place: &Place) -> Result<Option<Arc<Asset>>, EngineError> {
        let Some(model) = place.read(MODEL)? else { return Ok(None) };
        let text = (model, place.read(PAINT)?.unwrap_or_default());
        let base = place.read(BASE)?.unwrap_or_default();
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((p, a)) = last.as_ref()
            && *p == place.base
            && a.text == text
            && a.base == base
        {
            return Ok(Some(a.clone()));
        }
        let asset = Arc::new(Asset::build(place, text, base)?);
        *last = Some((place.base.clone(), asset.clone()));
        Ok(Some(asset))
    }

    /// Writes the list that changed and the `.glb`, and keeps the asset.
    fn save(&self, place: &Place, suffix: &str, asset: Asset) -> Result<Arc<Asset>, EngineError> {
        if let Some(dir) = place.base.parent() {
            std::fs::create_dir_all(dir).map_err(|e| failed(&place.shown, e))?;
        }
        let text = if suffix == MODEL { &asset.text.0 } else { &asset.text.1 };
        write_whole(&place.path(suffix), text.as_bytes())
            .map_err(|e| failed(&place.shown(suffix), e))?;
        let glb = place.path(".glb");
        if asset.mesh.face_count() == 0 {
            let _ = std::fs::remove_file(&glb);
        } else {
            let bytes = asset.glb(place.name()).map_err(|e| failed(&place.shown(".glb"), e))?;
            write_whole(&glb, &bytes).map_err(|e| failed(&place.shown(".glb"), e))?;
        }
        let asset = Arc::new(asset);
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) =
            (!bhippi_governor::memory_short()).then(|| (place.base.clone(), asset.clone()));
        Ok(asset)
    }

    fn model(&self, place: &Place, args: &Value) -> Result<ToolOutput, EngineError> {
        let shown = place.shown(MODEL);
        let new = lines(args)?;
        let old = self.load(place)?;
        if old.is_none() && place.path(".glb").exists() {
            return Err(EngineError::new(
                "file_exists",
                place.shown(".glb"),
                "A model with this name is already here, and it was not made with model_run.",
            )
            .fix("Use another name."));
        }
        let empty = History::default();
        let before = old.as_ref().map_or(&empty, |a| &a.history);
        let kept = keep(args, before.applied())?;
        let mut history = before.clone();
        while history.applied() > kept {
            history.undo();
        }
        let mut changes = Vec::new();
        for line in &new {
            let step = history.applied() + 1;
            let change = Command::parse(line)
                .map_err(|e| e.at_step(step))
                .and_then(|c| history.run(c))
                .map_err(|e| named(&shown, e))?;
            let mut said = json!({ "step": step, "did": format!("{}: {change}", line.trim()) });
            let faces: Vec<u32> = change.new_faces.iter().map(|f| f.0).collect();
            if !faces.is_empty() {
                said["new_faces"] = match faces.len() {
                    0..=12 => json!(faces),
                    // New ids follow each other.
                    n => json!(format!("{} to {}", faces[0], faces[n - 1])),
                };
            }
            changes.push(said);
        }
        // Undone steps are gone once something else was run or kept.
        while history.can_redo() {
            let last = history.commands().len() - 1;
            history.remove(last).map_err(|e| named(&shown, e))?;
        }
        let dry = flag(args, "dry_run");
        let base = old.as_ref().map(|a| a.base.clone()).unwrap_or_default();
        let text = (history.to_text(), old.as_ref().map(|a| a.text.1.clone()).unwrap_or_default());
        let asset = if dry {
            Arc::new(Asset::with(place, history, text, base))
        } else {
            self.save(place, MODEL, Asset::with(place, history, text, base))?
        };
        // The editor asks for the checks when the hand rests: they replay
        // the whole list.
        let found = match flag(args, NO_PICTURE) {
            true => Vec::new(),
            false => asset.history.checks(&Budget::default()),
        };
        let mesh = asset.history.mesh();
        let mut report = json!({
            "file": shown, "written": !dry, "glb": place.shown(".glb"),
            "steps": asset.history.applied(), "changes": changes,
            "mesh": mesh_facts(mesh), "problems": problems(&found),
            "next": if found.is_empty() {
                "Look at the picture; list ids with asset_inspect { faces }, then texture it with paint_run."
            } else {
                "Fix the problems (keep_steps goes back), then look again."
            },
        });
        if let Some(p) = &asset.problem {
            report["paint_problem"] = p.to_json()["error"].clone();
        }
        stack_report(&mut report, &asset);
        let mut out = ok(report);
        self.add_picture(&mut out, place, &asset, !flag(args, NO_PICTURE))?;
        Ok(out)
    }

    fn paint(&self, place: &Place, args: &Value) -> Result<ToolOutput, EngineError> {
        let shown = place.shown(PAINT);
        let new = lines(args)?;
        let asset = self.load(place)?.filter(|a| a.mesh.face_count() > 0).ok_or_else(|| {
            EngineError::new("no_mesh", place.shown(MODEL), "There is no mesh to paint yet.")
                .fix("Make it with model_run first.")
        })?;
        let old: Vec<&str> = steps(&asset.text.1).collect();
        let kept = keep(args, old.len())?;
        let resolution = match args.get("resolution").filter(|v| !v.is_null()) {
            None => resolution_of(&asset.text.1),
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (64..=4096).contains(n))
                .ok_or_else(|| {
                    EngineError::new("bad_argument", "resolution", "Not a texture size.")
                        .fix("Give a number from 64 to 4096, such as 1024.")
                })?,
        };
        let export = match args.get("export").and_then(Value::as_str) {
            None => None,
            Some(name) => {
                let known = ExportPreset::ALL.map(ExportPreset::name);
                let preset = ExportPreset::ALL.into_iter().find(|p| p.name() == name);
                let preset = preset.ok_or_else(|| {
                    EngineError::new("unknown_preset", "export", format!("No preset `{name}`."))
                        .suggest(bhippi_engine::world::did_you_mean(name, known))
                        .fix(format!("Use one of: {}.", known.join(", ")))
                })?;
                let to = need_str(args, "export_to")?;
                Some((preset, to))
            }
        };
        // With every old step kept, only the new ones run.
        let mut doc = match &asset.paint {
            Some(p) if kept == old.len() => p.doc.clone(),
            _ => {
                let mut doc = TextureDoc::new(asset.mesh.clone());
                for (i, l) in old[..kept].iter().enumerate() {
                    doc.run(l).map_err(|e| named(&shown, e.at_step(i + 1)))?;
                }
                doc
            }
        };
        for (i, line) in new.iter().enumerate() {
            doc.run(line).map_err(|e| named(&shown, e.at_step(kept + i + 1)))?;
        }
        let paint = Paint::finish(doc, resolution).map_err(|e| named(&shown, e))?;
        let dry = flag(args, "dry_run");
        let next = Asset {
            base: asset.base.clone(),
            text: (asset.text.0.clone(), paint.to_text()),
            history: asset.history.clone(),
            mesh: asset.mesh.clone(),
            paint: Some(paint),
            problem: None,
            result: asset.result.clone(),
            stack_problem: asset.stack_problem.clone(),
            trace: asset.trace.clone(),
            carried: None,
        };
        let mut next = next;
        if next.trace.is_none()
            && next.result.is_some()
            && next.paint.as_ref().is_some_and(|p| p.set.is_some())
        {
            // Painted for the first time with a stack on: work out the trace.
            let layers = &next.history.mesh().modifiers;
            next.trace = stack_traced(place.base.parent(), next.history.mesh(), layers, true).2;
        }
        next.carry_paint();
        let next = if dry { Arc::new(next) } else { self.save(place, PAINT, next)? };
        let Some(paint) = &next.paint else {
            return Err(failed(&shown, "the paint was lost"));
        };
        let mut report = json!({
            "file": shown, "written": !dry, "glb": place.shown(".glb"),
            "steps": kept + new.len(), "resolution": resolution,
            "layers": paint.doc.stack().layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            "baked": paint.doc.bakes().is_some(), "uv": uv_facts(&next),
            "next": match (paint.doc.uv().is_some(), paint.set.is_some()) {
                (false, _) => "It has no UVs: run uv_unwrap, then bake.",
                (true, false) => "Add layers: material_apply, or layer_add_fill with masks.",
                _ => "Look at the picture, then run asset_inspect for the asset gate.",
            },
        });
        if let Some((preset, to)) = export.filter(|_| !dry) {
            let Some(set) = &paint.set else {
                return Err(EngineError::new(
                    "nothing_to_export",
                    "export",
                    "There are no layers yet.",
                ));
            };
            // Their names take no other characters.
            let name: String = place
                .name()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
                .collect();
            let dir = inside(place.root(), to)?;
            let files =
                bhippi_texture::export(set, preset, &dir, &name).map_err(|e| failed(to, e))?;
            report["exported"] = files
                .iter()
                .filter_map(|f| f.file_name())
                .map(|f| json!(format!("{}/{}", to.trim_end_matches('/'), f.to_string_lossy())))
                .collect();
        }
        let mut out = ok(report);
        self.add_picture(&mut out, place, &next, !flag(args, NO_PICTURE))?;
        Ok(out)
    }

    fn add_picture(
        &self,
        out: &mut ToolOutput,
        place: &Place,
        asset: &Asset,
        picture: bool,
    ) -> Result<(), EngineError> {
        if !picture || asset.mesh.face_count() == 0 {
            return Ok(());
        }
        let caption = caption(place.name(), &VIEWS[..1], asset.set().is_some());
        show(out, &asset.picture(&VIEWS[..1], 512, SHADES), caption)
    }

    fn inspect(
        &self,
        root: &Path,
        file: &str,
        place: Option<Place>,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        let own = match &place {
            Some(p) => self.load(p)?.map(|a| (p, a)),
            None => None,
        };
        let faces = args.get("faces").and_then(Value::as_str);
        let Some((place, asset)) = own else {
            if faces.is_some() {
                return Err(EngineError::new(
                    "not_editable",
                    file,
                    "Only assets made with model_run have faces to name.",
                )
                .fix("Leave `faces` out, or model the asset with model_run."));
            }
            let path = inside(root, file)?;
            let check = check_asset(&path, file, &Expect::from_plan(root, file))?;
            let mut out = ok(json!({ "file": file, "gate": check }));
            let model = read(&path, file)?;
            self.add_drawn(&mut out, file, &model, &VIEWS[..1], 512, false, None)?;
            return Ok(out);
        };
        let mut report = json!({
            "file": place.shown(MODEL), "steps": asset.history.applied(),
            "mesh": mesh_facts(asset.history.mesh()),
            "problems": problems(&asset.history.checks(&Budget::default())),
            "uv": uv_facts(&asset),
        });
        if let Some(which) = faces {
            report["faces"] = face_list(asset.history.mesh(), which)?;
        }
        stack_report(&mut report, &asset);
        if let Some(p) = &asset.problem {
            report["paint_problem"] = p.to_json()["error"].clone();
        }
        let glb = place.shown(".glb");
        if asset.mesh.face_count() > 0 {
            let path = place.path(".glb");
            // Made again when someone deleted it.
            if !path.exists() {
                let bytes = asset.glb(place.name()).map_err(|e| failed(&glb, e))?;
                std::fs::write(&path, bytes).map_err(|e| failed(&glb, e))?;
            }
            let check = check_asset(&path, &glb, &Expect::from_plan(root, &glb))?;
            report["gate"] = json!(check);
        }
        let mut out = ok(report);
        self.add_picture(&mut out, place, &asset, !flag(args, NO_PICTURE))?;
        Ok(out)
    }

    fn render(
        &self,
        root: &Path,
        file: &str,
        place: Option<Place>,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        let names: Vec<&str> = if flag(args, "turnaround") {
            TURNAROUND.to_vec()
        } else {
            vec![args.get("view").and_then(Value::as_str).unwrap_or("three_quarter")]
        };
        let views = match args.get("angle").filter(|a| !a.is_null()) {
            Some(angle) => vec![angle_of(angle)?],
            None => names
                .iter()
                .map(|n| {
                    let known = VIEWS.map(|v| v.0);
                    VIEWS.into_iter().find(|v| v.0 == *n).ok_or_else(|| {
                        EngineError::new("unknown_view", "view", format!("No view `{n}`."))
                            .suggest(bhippi_engine::world::did_you_mean(n, known))
                            .fix(format!("Use one of: {}.", known.join(", ")))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?,
        };
        let poses = args.get("pose").and_then(Value::as_str).unwrap_or_default();
        let poses: Vec<&str> = poses.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
        let panels = views.len() * poses.len().max(1);
        if panels > PANELS {
            let why = format!("{panels} pictures are too many for one sheet.");
            return Err(EngineError::new("bad_argument", "pose", why)
                .fix(format!("Ask for {PANELS} at most: poses times views.")));
        }
        let size = args.get("size").and_then(Value::as_u64);
        let size = size.map_or(if panels > 1 { 360 } else { 640 }, |s| s.clamp(128, 1024) as u32);
        let save = match args.get("save").and_then(Value::as_str) {
            Some(s) if !s.to_ascii_lowercase().ends_with(".png") => {
                return Err(EngineError::new("bad_name", s, "Pictures are saved as .png."));
            }
            Some(s) => Some((s, inside(root, s)?)),
            None => None,
        };
        let wireframe = flag(args, "wireframe");
        let own = match &place {
            Some(p) if !wireframe && poses.is_empty() => self.load(p)?.map(|a| (p, a)),
            _ => None,
        }
        // Asked for the file itself: the list may have changed since, or the
        // file been put there by something else.
        .filter(|(p, a)| {
            !flag(args, FILE_ITSELF) || a.glb(p.name()).ok() == std::fs::read(p.path(".glb")).ok()
        });
        let names: Vec<String> = match poses.is_empty() {
            true => views.iter().map(|v| v.0.to_string()).collect(),
            false => poses
                .iter()
                .flat_map(|p| views.iter().map(move |v| format!("{p} {}", v.0)))
                .collect(),
        };
        let report = json!({
            "file": file, "views": names, "panels": panels, "pixels_per_view": size,
            "saved": save.as_ref().map(|s| s.0),
            "next": "Compare it with the reference in picture_compare (same views, same order, `panels` as here).",
        });
        let mut out = ok(report);
        if let Some((place, asset)) = own {
            if asset.mesh.face_count() == 0 {
                return Err(EngineError::new("nothing_drawn", file, "The asset has no faces yet."));
            }
            let img = asset.picture(&views, size, SHADES);
            write_picture(&img, save)?;
            show(&mut out, &img, caption(place.name(), &views, asset.set().is_some()))?;
            return Ok(out);
        }
        // The mesh list itself is not a model file: its .glb is.
        let shown = place.map_or_else(|| file.to_string(), |p| p.shown(".glb"));
        let model = read(&inside(root, &shown)?, &shown)?;
        if poses.is_empty() {
            self.add_drawn(&mut out, &shown, &model, &views, size, wireframe, save)?;
            return Ok(out);
        }
        let poses = poses.iter().map(|p| pose_of(p, &model)).collect::<Result<Vec<_>, _>>()?;
        let img = draw_poses(&model, &poses, &views, size, wireframe)
            .map_err(|e| EngineError::new("render_failed", shown.as_str(), e))?;
        write_picture(&img, save)?;
        show(&mut out, &img, format!("{shown}, from left to right: {}.", names.join(", ")))?;
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_drawn(
        &self,
        out: &mut ToolOutput,
        file: &str,
        model: &Model,
        views: &[(&'static str, f32, f32)],
        size: u32,
        wireframe: bool,
        save: Option<(&str, PathBuf)>,
    ) -> Result<(), EngineError> {
        let img = draw_model(model, views, size, wireframe, SHADES)
            .map_err(|e| EngineError::new("render_failed", file, e))?;
        write_picture(&img, save)?;
        show(out, &img, caption(file, views, model.is_textured()))
    }
}

impl Place {
    /// The project's folder: the path without what the agent wrote.
    fn root(&self) -> &Path {
        let depth = self.shown.split('/').filter(|p| !p.is_empty() && *p != ".").count();
        self.base.ancestors().nth(depth).unwrap_or(&self.base)
    }
}

fn read(path: &Path, shown: &str) -> Result<Model, EngineError> {
    bhippi_formats::read(path).map_err(|e| {
        EngineError::new("bad_model", shown, e.to_string()).fix("Give a 3D file that exists.")
    })
}

fn write_picture(img: &RgbaImage, save: Option<(&str, PathBuf)>) -> Result<(), EngineError> {
    let Some((shown, path)) = save else { return Ok(()) };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| failed(shown, e))?;
    }
    std::fs::write(&path, png(img)?).map_err(|e| failed(shown, e))
}

/// `[turn, lift]` in degrees.
fn angle_of(value: &Value) -> Result<Shot, EngineError> {
    let list = value.as_array().into_iter().flatten().filter_map(Value::as_f64);
    let list: Vec<f32> = list.map(|n| n as f32).collect();
    match list[..] {
        [turn, lift] => Ok((ANGLE, turn, lift.clamp(-89.0, 89.0))),
        _ => Err(EngineError::new("bad_argument", "angle", "`angle` is two numbers.")
            .fix("Write [turn, lift] in degrees: [35, 22]; [0, 0] is the front.")),
    }
}

fn caption(name: &str, views: &[(&'static str, f32, f32)], textured: bool) -> String {
    let look = if textured { "with its textures" } else { "in plain grey (no textures)" };
    let list: Vec<&str> = views.iter().map(|v| v.0).collect();
    if let [one] = list[..] {
        return format!("{name}, {one} view, {look}.");
    }
    format!("{name}, from left to right: {}, all at one scale, {look}.", list.join(", "))
}

fn uv_facts(asset: &Asset) -> Value {
    let Some((paint, uv)) = asset.paint.as_ref().and_then(|p| Some((p, p.doc.uv()?))) else {
        return Value::Null;
    };
    let r = bhippi_texture::uv::report(&asset.mesh, uv);
    let per_metre = paint.resolution as f32 / uv.resolution.max(1) as f32;
    let two = |v: f32| (f64::from(v) * 100.0).round() / 100.0;
    json!({
        "charts": r.charts, "flipped": r.flipped, "overlapping": r.overlapping, "outside": r.outside,
        "stretch_mean": two(r.mean_stretch), "stretch_most": two(r.max_stretch),
        "texels_per_metre": [two(r.density_min * per_metre), two(r.density_max * per_metre)],
        "texture_used": two(r.coverage),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let d =
                std::env::temp_dir().join(format!("bhippi-asset-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rig_glb_preserves_joint_hierarchy_and_weights_at_seams() {
        let dir = Dir::new("rig");
        let path = dir.0.join("rig.glb");
        let commands = "bhippi-commands 1
box position=[0,0,1] size=[1,1,2]
bone index=0 label=base parent=0 head=[0,0,0] tail=[0,0,1]
bone index=1 label=tip parent=1 head=[0,0,1] tail=[0,0,2]
bind_weights";
        let data = glb_of("rig", commands.into(), String::new(), String::new()).unwrap();
        std::fs::write(&path, data).unwrap();
        let model = bhippi_formats::read(&path).unwrap();
        let skin = model.meshes[0].skin.as_ref().unwrap();
        assert_eq!(skin.bones.len(), 2);
        assert_eq!(model.bones[skin.bones[1]].parent, Some(skin.bones[0]));
        assert_eq!(skin.weights.len(), skin.bind_positions.len());
        assert!(skin.weights.len() >= 8);
        for w in &skin.weights {
            assert!((w.iter().sum::<f32>() - 1.).abs() < 1e-5);
        }
    }

    #[test]
    fn shape_keys_and_ik_rig_export_as_morph_targets() {
        let dir = Dir::new("shape-keys");
        let path = dir.0.join("keys.glb");
        let commands = "bhippi-commands 1
box position=[0,0,1] size=[1,1,2]
shape_key label=stretch value=0.25
shape_key_move label=stretch vertices=[4,5,6,7] by=[0,0,0.5]
bone index=0 label=base parent=0 head=[0,0,0] tail=[0,0,1]
bone index=1 label=tip parent=1 head=[0,0,1] tail=[0,0,2]
bind_weights
ik_chain index=0 label=reach tip=1 length=2 target=[0.5,0,1.5] pole=[1,0,1]";
        let data = glb_of("keys", commands.into(), String::new(), String::new()).unwrap();
        std::fs::write(&path, data).unwrap();
        let model = bhippi_formats::read(&path).unwrap();
        assert_eq!(model.morph_channels.len(), 1);
        assert_eq!(model.morph_channels[0].name, "stretch");
        assert!((model.morph_channels[0].weight - 0.25).abs() < 1e-6);
        let shape = &model.meshes[0].morphs[0].shapes[0];
        // The four named corners (each copy per face), moved up (Y up) by 0.5.
        let moved: Vec<_> = shape.positions.iter().filter(|p| **p != [0.; 3]).collect();
        assert!(moved.len() >= 4);
        for p in moved {
            assert!((p[1] - 0.5).abs() < 1e-6 && p[0] == 0. && p[2] == 0., "{p:?}");
        }
        assert_eq!(model.meshes[0].skin.as_ref().unwrap().bones.len(), 2);
    }

    #[test]
    fn heat_binding_covers_both_base_humans() {
        let commands = "bhippi-commands 1
bone index=0 label=torso parent=0 head=[0,0,0.85] tail=[0,0,1.45]
bone index=1 label=head parent=1 head=[0,0,1.45] tail=[0,0,1.75]
bone index=2 label=arm.L parent=1 head=[0.15,0,1.4] tail=[0.55,0,1.0]
mirror_bone index=2 label=arm.R parent=1
bone index=4 label=leg.L parent=1 head=[0.1,0,0.85] tail=[0.1,0,0.05]
mirror_bone index=4 label=leg.R parent=1
bind_weights";
        for gender in ["female", "male"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("library/base-human-{gender}.base.txt"));
            let mesh = Mesh::from_text(&std::fs::read_to_string(path).unwrap()).unwrap();
            let history = History::from_text(mesh, commands).unwrap();
            let mesh = history.mesh();
            let mut used = [false; 6];
            let key = |p: [f32; 3]| p.map(|x| if x == 0. { 0 } else { x.to_bits() });
            let vertices: std::collections::HashMap<_, _> =
                mesh.vertices().map(|v| (key(mesh.position(v).unwrap()), v)).collect();
            for v in mesh.vertices() {
                let row = mesh.rig.weights(v).unwrap();
                let [x, y, z] = mesh.position(v).unwrap();
                let other = mesh.rig.weights(vertices[&key([-x, y, z])]).unwrap();
                for &(bone, weight) in row {
                    let reflected = [0, 1, 3, 2, 5, 4][bone];
                    let opposite = other.iter().find(|p| p.0 == reflected).map_or(0., |p| p.1);
                    assert!((weight - opposite).abs() < 1e-5, "{gender} {v:?} {row:?} {other:?}");
                }
                assert!((1..=4).contains(&row.len()));
                assert!((row.iter().map(|p| p.1).sum::<f32>() - 1.).abs() < 1e-5);
                used[row[0].0] = true;
            }
            assert!(used.into_iter().all(|x| x));
        }
    }

    fn said(o: &ToolOutput) -> Value {
        serde_json::from_str(o.content[0]["text"].as_str().unwrap()).unwrap()
    }

    /// The picture of an answer, and that it has a caption.
    fn picture(o: &ToolOutput) -> RgbaImage {
        use base64::Engine as _;
        assert_eq!(o.content[1]["type"], "image");
        assert!(
            o.content[2]["text"].as_str().unwrap().contains("view")
                || o.content[2]["text"].as_str().unwrap().contains("left to right")
        );
        let data = o.content[1]["data"].as_str().unwrap();
        let png = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
        image::load_from_memory(&png).unwrap().to_rgba8()
    }

    const STOOL: [&str; 5] = [
        "box position=[0, 0, 0.43] size=[0.4, 0.4, 0.04]",
        "cylinder position=[0.15, 0.15, 0.21] radius=0.02 depth=0.42 segments=12",
        "mirror axis=x merge=0.0001",
        "mirror axis=y merge=0.0001",
        "union",
    ];

    /// The seat is made after the mirrors, so it is not doubled.
    fn stool() -> Vec<&'static str> {
        vec![STOOL[1], STOOL[2], STOOL[3], STOOL[0], STOOL[4]]
    }

    const WOOD: [&str; 5] = [
        "uv_unwrap resolution=256",
        "bake resolution=128 ao_samples=8",
        "layer_add_fill name=wood base_color=[0.5, 0.32, 0.18] roughness=0.6",
        "layer_add_fill name=edges base_color=[0.75, 0.6, 0.42] roughness=0.4",
        "mask_generator layer=edges kind=edge_wear",
    ];

    /// G4.26: an agent keeps a modifier stack with model_run lines and
    /// sees it, and its result, in every answer.
    #[test]
    fn an_agent_sees_the_modifier_stack_and_its_result() {
        let d = Dir::new("stack");
        let t = AssetTools::default();
        let model = "assets/models/ring.model.txt";
        let run = |args: Value| said(&t.call(&d.0, "model_run", &args).unwrap());
        let lines = [
            "box position=[0.5, 0, 0.5] size=[0.2, 0.01, 0.2]",
            "remove_faces faces=[0, 1, 3, 4, 5]",
            "modifier_screw at=0 axis=z degrees=360 steps=24 height=0",
        ];
        let r = run(json!({ "file": model, "commands": lines, NO_PICTURE: true }));
        assert_eq!(r["modifiers"][0]["modifier"], "screw axis=z degrees=360 steps=24 height=0");
        assert_eq!(r["modifiers"][0]["on"], true);
        assert_eq!(r["mesh"]["faces"], 1, "the cage is the profile");
        assert_eq!(r["result"]["faces"], 96, "{r}");
        assert_eq!(r["result"]["closed"], true, "{r}");
        let off = run(
            json!({ "file": model, "commands": ["modifier_switch at=0 on=0"], NO_PICTURE: true }),
        );
        assert!(off.get("result").is_none(), "{off}");
        let bad = t.call(
            &d.0,
            "model_run",
            &json!({ "file": model, "commands": ["modifier_bevel at=5 width=0.1"] }),
        );
        assert_eq!(bad.unwrap_err().code, "missing_modifier");
    }

    /// G4.26 follow-up: paint follows a stack that keeps faces' identity
    /// into the .glb and the pictures; one that rebuilds faces leaves the
    /// result in clay and the answer says why.
    #[test]
    fn paint_follows_the_stack_where_faces_keep_their_identity() {
        let d = Dir::new("painted-stack");
        let t = AssetTools::default();
        let (model, paint) = ("assets/models/stool.model.txt", "assets/models/stool.paint.txt");
        let glb = d.0.join("assets/models/stool.glb");
        let run = |tool: &str, args: Value| t.call(&d.0, tool, &args).unwrap();
        run("model_run", json!({ "file": model, "commands": stool(), NO_PICTURE: true }));
        run("paint_run", json!({ "file": paint, "commands": WOOD, "resolution": 64 }));
        let faces = |file: &bhippi_formats::Model| -> usize {
            file.meshes.iter().map(|m| m.indices.len() / 3).sum()
        };
        let plain = bhippi_formats::read(&glb).unwrap();
        assert!(plain.is_textured());
        let before = faces(&plain);

        let lines = ["modifier_subdivision at=0 levels=1"];
        let smooth = run("model_run", json!({ "file": model, "commands": lines }));
        let s = said(&smooth);
        assert!(s.get("paint_note").is_none(), "{s}");
        let file = bhippi_formats::read(&glb).unwrap();
        assert!(file.is_textured(), "the paint follows the subdivision");
        assert!(faces(&file) > before * 3, "{} {before}", faces(&file));
        let brown = picture(&smooth);
        let mean = |i: &RgbaImage, c: usize| i.pixels().map(|p| u64::from(p[c])).sum::<u64>();
        assert!(mean(&brown, 0) > mean(&brown, 2), "the picture is painted too");

        let lines = ["modifier_decimate at=1 ratio=0.5"];
        let r =
            said(&run("model_run", json!({ "file": model, "commands": lines, NO_PICTURE: true })));
        let note = r["paint_note"].as_str().unwrap_or_default();
        assert!(note.contains("decimate") && note.contains("clay"), "{r}");
        assert!(!bhippi_formats::read(&glb).unwrap().is_textured(), "clay until applied");
    }

    /// C17, the way an agent works: block out, look, fix, paint, inspect,
    /// turn around; every answer has numbers and a captioned picture.
    #[test]
    fn an_agent_models_paints_inspects_and_turns_an_asset() {
        let d = Dir::new("stool");
        let t = AssetTools::default();
        let (model, glb) = ("assets/models/stool.model.txt", "assets/models/stool.glb");
        let run = |tool: &str, args: Value| t.call(&d.0, tool, &args);

        // A dry run says the same and writes nothing.
        let args = json!({ "file": model, "commands": stool(), "dry_run": true });
        let dry = said(&run("model_run", args).unwrap());
        assert_eq!(dry["written"], false);
        assert!(!d.0.join("assets").exists());
        let made = run("model_run", json!({ "file": model, "commands": stool() })).unwrap();
        let m = said(&made);
        assert_eq!(
            (m["mesh"].clone(), m["changes"].clone()),
            (dry["mesh"].clone(), dry["changes"].clone())
        );
        assert_eq!(m["mesh"]["size_m"], json!([0.4, 0.4, 0.45]), "{m}");
        assert_eq!(
            (m["mesh"]["parts"].as_u64(), m["mesh"]["closed"].as_bool()),
            (Some(1), Some(true))
        );
        assert_eq!(m["problems"], json!([]), "{m}");
        let grey = picture(&made);
        assert_eq!(grey.dimensions(), (512, 512));
        assert!(
            crate::picture::check(&grey).problems.is_empty(),
            "{:?}",
            crate::picture::check(&grey)
        );

        // Going back and on: the last step again, and one that fails.
        let list = std::fs::read_to_string(d.0.join(model)).unwrap();
        let again = json!({ "file": model, "keep_steps": 4, "commands": ["union"] });
        assert_eq!(said(&run("model_run", again).unwrap())["steps"], 5);
        assert_eq!(std::fs::read_to_string(d.0.join(model)).unwrap(), list);
        let bad = json!({ "file": model, "commands": ["cube position=[0, 0, 1] size=0.1", "bevle edges=[0] width=0.01"] });
        let e = run("model_run", bad).err().unwrap();
        assert_eq!((e.code.as_str(), e.did_you_mean[0].as_str()), ("unknown_command", "bevel"));
        assert!(e.location.contains("step 7"), "{e}");
        assert_eq!(std::fs::read_to_string(d.0.join(model)).unwrap(), list, "nothing changed");

        // The ids a command needs.
        let top = said(&run("asset_inspect", json!({ "file": model, "faces": "+z" })).unwrap());
        let listed = top["faces"]["listed"].as_array().unwrap();
        assert!(listed.iter().any(|f| f["middle"][2] == 0.45 && f["normal"][2] == 1.0), "{top}");
        assert!(top["gate"]["passed"].as_bool().unwrap(), "{top}");

        // Paint, with the same promises.
        let paint = "assets/models/stool.paint.txt";
        let args = json!({ "file": paint, "commands": WOOD, "resolution": 256, "dry_run": true });
        assert_eq!(said(&run("paint_run", args).unwrap())["written"], false);
        assert!(!d.0.join(paint).exists());
        let args = json!({ "file": paint, "commands": WOOD, "resolution": 256,
            "export": "unreal", "export_to": "out" });
        let painted = run("paint_run", args).unwrap();
        let p = said(&painted);
        assert_eq!(p["layers"], json!(["wood", "edges"]));
        assert_eq!(
            (p["uv"]["overlapping"].as_u64(), p["uv"]["outside"].as_u64()),
            (Some(0), Some(0)),
            "{p}"
        );
        assert!(
            d.0.join("out/T_stool_ORM.png").is_file() && p["exported"][0] == "out/T_stool_BC.png",
            "{p}"
        );
        let brown = picture(&painted);
        let mean = |i: &RgbaImage, c: usize| i.pixels().map(|p| u64::from(p[c])).sum::<u64>();
        assert!(mean(&brown, 0) > mean(&brown, 2) && mean(&grey, 0) <= mean(&grey, 2));

        // The .glb holds it all, and our reader and the gate agree.
        let file = bhippi_formats::read(&d.0.join(glb)).unwrap();
        assert!(file.warnings.is_empty() && file.is_textured());
        let (lo, hi) = file.bounds().unwrap();
        assert!(lo[1].abs() < 1e-6 && (hi[1] - 0.45).abs() < 1e-6, "Y is up");
        let seen = said(&run("asset_inspect", json!({ "file": glb })).unwrap());
        assert!(seen["gate"]["passed"].as_bool().unwrap(), "{seen}");
        assert_eq!(seen["gate"]["facts"]["size_m"]["y_up"], 0.45);
        assert_eq!(seen["gate"]["facts"]["textures"][0], "256 x 256");

        // Changing the mesh keeps the paint.
        let taller = json!({ "file": model, "commands": ["box position=[0, 0, 0.475] size=[0.3, 0.3, 0.06]", "union"] });
        let r = said(&run("model_run", taller).unwrap());
        assert!(r.get("paint_problem").is_none(), "{r}");
        assert!(bhippi_formats::read(&d.0.join(glb)).unwrap().is_textured());

        // Four views at one scale, saved for picture_compare.
        let args =
            json!({ "file": model, "turnaround": true, "size": 200, "save": "docs/stool.png" });
        let turn = run("asset_render", args).unwrap();
        assert_eq!(said(&turn)["views"], json!(["front", "right", "back", "left"]));
        let sheet = picture(&turn);
        assert_eq!(sheet.dimensions(), (800, 200));
        let saved = image::open(d.0.join("docs/stool.png")).unwrap().to_rgba8();
        assert_eq!(saved, sheet);
        let same = crate::picture::compare(&saved, &sheet, 4);
        assert!(same.score > 99.0 && same.panels.len() == 4);
    }

    /// The worked examples in `engine_docs` do what they say: the chair has
    /// the size written there and passes the gate, and each material runs.
    /// `BHIPPI_SHOW=<folder>` saves the pictures to look at.
    #[test]
    fn the_recipes_in_the_docs_work() {
        use crate::docs::{example, topic};
        let d = Dir::new("recipes");
        let t = AssetTools::default();
        let show = std::env::var("BHIPPI_SHOW").ok();
        let keep = |name: &str, o: &ToolOutput| {
            if let Some(dir) = &show {
                picture(o).save(format!("{dir}/{name}.png")).unwrap();
            }
        };
        let (model, texturing) = (topic("modelling"), topic("texturing"));
        let chair = "assets/models/chair.model.txt";
        let args = json!({ "file": chair, "commands": example(&model, "model") });
        let made = t.call(&d.0, "model_run", &args).unwrap();
        assert_eq!(said(&made)["mesh"]["size_m"], json!([0.45, 0.45, 0.94]));
        assert_eq!(said(&made)["problems"], json!([]));
        keep("chair", &made);
        for name in ["metal", "wood", "stone", "fabric", "skin"] {
            let mut lines = example(&texturing, "start");
            lines.extend(example(&texturing, name));
            assert!(lines.len() > 5, "{name}");
            // The same recipe, small enough for a test.
            let lines: Vec<String> = lines
                .iter()
                .map(|l| match show {
                    Some(_) => l.clone(),
                    None => l
                        .replace("resolution=1024", "resolution=256")
                        .replace("resolution=512", "resolution=128 ao_samples=8"),
                })
                .collect();
            let size = if show.is_some() { 1024 } else { 256 };
            let paint = json!({ "file": "assets/models/chair.paint.txt", "keep_steps": 0,
                "commands": lines, "resolution": size });
            let o = t.call(&d.0, "paint_run", &paint).unwrap_or_else(|e| panic!("{name}: {e}"));
            keep(name, &o);
            let faults = crate::picture::check(&picture(&o)).problems;
            assert!(faults.is_empty(), "{name}: {faults:?}");
            let seen = t.call(&d.0, "asset_inspect", &json!({ "file": chair })).unwrap();
            assert_eq!(said(&seen)["gate"]["passed"], true, "{name}: {}", said(&seen)["gate"]);
        }
        let o =
            t.call(&d.0, "asset_render", &json!({ "file": chair, "turnaround": true })).unwrap();
        keep("turnaround", &o);
        let o = t.call(&d.0, "asset_render", &json!({ "file": chair, "wireframe": true }));
        if let Ok(o) = o {
            keep("wireframe", &o);
        }
    }

    #[test]
    fn wrong_calls_are_named_and_change_nothing() {
        let d = Dir::new("wrong");
        let t = AssetTools::default();
        let cube = json!(["cube position=[0, 0, 0.5] size=1"]);
        for (tool, args, code) in [
            ("model_run", json!({ "file": "../a.model.txt", "commands": cube }), "bad_path"),
            ("model_run", json!({ "file": "a.txt", "commands": cube }), "bad_name"),
            ("model_run", json!({ "file": "a.glb", "commands": cube }), "bad_name"),
            ("model_run", json!({ "file": "a.model.txt", "commands": "cube" }), "bad_argument"),
            ("model_run", json!({ "file": "a.model.txt", "keep_steps": 3 }), "bad_argument"),
            ("paint_run", json!({ "file": "a.paint.txt", "commands": ["uv_unwrap"] }), "no_mesh"),
            ("asset_inspect", json!({ "file": "none.glb" }), "bad_model"),
            ("asset_render", json!({ "file": "none.glb" }), "bad_model"),
            ("asset_render", json!({ "file": "none.glb", "view": "frnt" }), "unknown_view"),
            ("asset_render", json!({ "file": "none.glb", "save": "a.jpg" }), "bad_name"),
        ] {
            let e = t.call(&d.0, tool, &args).err().unwrap_or_else(|| panic!("{args}"));
            assert_eq!(e.code, code, "{args}: {e}");
        }
        assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 0);
        // A model somebody else made is never written over.
        std::fs::write(d.0.join("bought.glb"), b"theirs").unwrap();
        let e = t.call(&d.0, "model_run", &json!({ "file": "bought.model.txt", "commands": cube }));
        assert_eq!(e.err().unwrap().code, "file_exists");
        assert_eq!(std::fs::read(d.0.join("bought.glb")).unwrap(), b"theirs");
        // Paint that needs what is not there says so.
        t.call(&d.0, "model_run", &json!({ "file": "a.model.txt", "commands": cube })).unwrap();
        for (line, code) in
            [("layer_set layer=none opacity=1", "unknown_layer"), ("uv_unwrapp", "unknown_command")]
        {
            let e =
                t.call(&d.0, "paint_run", &json!({ "file": "a.paint.txt", "commands": [line] }));
            assert_eq!(e.err().unwrap().code, code, "{line}");
        }
        assert!(!d.0.join("a.paint.txt").exists());
    }

    /// A clip is judged from one sheet of its poses, a part from any side.
    #[test]
    fn poses_and_angles_are_drawn() {
        use bhippi_formats::glb::{Motion, Part, write_rigged};
        let d = Dir::new("poses");
        let part = Part {
            asset: GlbAsset {
                name: "flag".into(),
                positions: vec![[-0.5, 0., 0.], [0.5, 0., 0.], [0.5, 1., 0.], [-0.5, 1., 0.]],
                normals: vec![[0., 0., 1.]; 4],
                indices: vec![0, 1, 2, 0, 2, 3],
                ..GlbAsset::default()
            },
            joints: vec![[0; 4]; 4],
            weights: vec![[1., 0., 0., 0.]; 4],
            ..Part::default()
        };
        let turn = std::f32::consts::FRAC_1_SQRT_2;
        let clip = Motion {
            name: "big wave".into(),
            times: vec![0., 1.],
            turns: vec![(0, vec![[0., 0., 0., 1.], [0., 0., turn, turn]])],
            root: vec![[0.; 3]; 2],
            ..Motion::default()
        };
        let bones = [("pole".to_string(), None, [0.; 3])];
        std::fs::write(
            d.0.join("flag.glb"),
            write_rigged("flag", &[part], &bones, &[clip]).unwrap(),
        )
        .unwrap();
        let t = AssetTools::default();
        let draw = |more: Value| {
            let mut args = json!({ "file": "flag.glb", "size": 200 });
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            t.call(&d.0, "asset_render", &args)
        };
        for (args, code) in [
            (json!({ "pose": "big wav 0.5" }), "unknown_clip"),
            (json!({ "pose": "big wave soon" }), "bad_argument"),
            (json!({ "pose": (["big wave"; 13].join(",")) }), "bad_argument"),
            (json!({ "angle": [10] }), "bad_argument"),
        ] {
            assert_eq!(draw(args.clone()).err().unwrap().code, code, "{args}");
        }
        if let Err(e) = Viewer::new() {
            eprintln!("no graphics here: {e}");
            return;
        }
        let out = draw(json!({ "pose": "big wave, big wave 1", "view": "front" })).unwrap();
        assert_eq!(said(&out)["panels"], 2);
        let sheet = picture(&out);
        assert_eq!(sheet.dimensions(), (400, 200));
        let half = |x| imageops::crop_imm(&sheet, x, 0, 200, 200).to_image();
        assert_ne!(half(0), half(200), "two times of the clip differ");
        let angle = |turn: f32| picture(&draw(json!({ "angle": [turn, 10.0] })).unwrap());
        assert_ne!(angle(0.0), angle(60.0));
    }

    /// Any other 3D file is drawn by the viewer, with a wireframe if asked.
    #[test]
    fn other_files_are_drawn_by_the_viewer() {
        let d = Dir::new("other");
        let quad = "v -1 0 -1\nv 1 0 -1\nv 1 0 1\nv -1 0 1\nv 0 2 0\nf 1 2 3 4\nf 2 1 5\nf 3 2 5\nf 4 3 5\nf 1 4 5\n";
        std::fs::write(d.0.join("tent.obj"), quad).unwrap();
        let Err(e) = Viewer::new() else {
            let t = AssetTools::default();
            let o =
                t.call(&d.0, "asset_render", &json!({ "file": "tent.obj", "size": 200 })).unwrap();
            let solid = picture(&o);
            assert!(crate::picture::check(&solid).subject.is_some());
            let args = json!({ "file": "tent.obj", "size": 200, "wireframe": true });
            assert_ne!(picture(&t.call(&d.0, "asset_render", &args).unwrap()), solid);
            let seen =
                said(&t.call(&d.0, "asset_inspect", &json!({ "file": "tent.obj" })).unwrap());
            assert!(seen["gate"]["passed"].as_bool().unwrap(), "{seen}");
            return;
        };
        eprintln!("no graphics here: {e}");
    }
}
