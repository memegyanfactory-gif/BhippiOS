//! `draw_run` (engine plan G3.22): 2D pictures as lists of commands, for
//! agents; and what the Draw editor shares with it: reading a project's
//! pictures and 3D models for a list, and writing what the game loads.
//!
//! A picture is `hero.draw.txt`. Beside it, made again after each change:
//! `hero.png` (the frames or tiles in one sheet), `hero.sheet.json` (its
//! grid and clips as scene components) when there is more than one cell,
//! and `hero.svg` for a vector picture. On request also at any other size,
//! or each frame as a file of its own, such as for a picture maker.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use bhippi_draw::doc::steps;
use bhippi_draw::{DrawDoc, Loader, Pic, SUFFIX, Wanted, sheet, tiles};
use bhippi_engine::viewer::{View, Viewer};
use bhippi_engine::world::EngineError;
use bhippi_geom::CommandError;
use bhippi_mcp::rpc::{ToolOutput, tool_def as tool};
use bhippi_media::{Place, Problem, drawing, files};
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};

use crate::agent::{inside, need_str, ok};
use crate::asset_tools::show;

/// The picture an answer carries is about this big.
const SHOWN: usize = 640;
/// Pictures brought in that are kept, so running a list again is quick.
const KEPT: usize = 8;
/// Biggest map `draw_run` turns into tiles.
const MAP: usize = 256;

pub(crate) fn definitions() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    vec![tool(
        "draw_run",
        "Draws 2D art with a list of commands: pixel sprites, smooth pictures, exact curves and circles, figures with joints, animation frames, tilesets, sprites made from 3D models. Writes the .png sheet (and .svg), returns a picture with rulers and numbers; over a `reference` also how far off the lines are. Read engine_docs `drawing` first.",
        json!({
            "file": s("In the project, ends in .draw.txt: assets/sprites/hero.draw.txt; a new one is made"),
            "commands": { "type": "array", "items": { "type": "string" }, "description": "[\"canvas size=[32, 32]\", …]; none just shows it" },
            "keep_steps": { "type": "integer", "description": "Keep only this many steps of the list, then run the commands" },
            "map": { "type": "array", "items": { "type": "string" }, "description": "With a 16-tile ground: rows of # (ground) and . ; returns the tilemap component and a picture of it" },
            "dry_run": { "type": "boolean", "description": "Show the result, write nothing" },
            "frame": { "type": "integer", "description": "Show this frame large, with rulers and joints (from 0)" },
            "area": { "type": "array", "items": { "type": "number" }, "description": "Show only this part: [left, top, width, height] in its pixels" },
            "grid": { "type": "number", "description": "Show lines every so many pixels" },
            "export": s("Also write it to this .png, or each frame as a .png into this folder"),
            "scale": { "type": "number", "description": "Size of the export (1); smooth shapes stay sharp" },
            "replace": { "type": "boolean", "description": "The export may take the place of other files" },
        }),
        &["file"],
    )]
}

fn named(file: &str, e: CommandError) -> EngineError {
    EngineError::new(e.code, format!("{file}: {}", e.location), e.message)
        .suggest(e.did_you_mean)
        .fix(e.fix)
}

fn failed(file: &str, e: impl ToString) -> EngineError {
    EngineError::new("write_failed", file, e.to_string())
}

fn refused(p: Problem) -> EngineError {
    EngineError::new(p.code, "export", p.message).fix(p.fix)
}

/// What an agent asks to look at: a frame, a part of it, lines.
fn wanted(args: &Value, doc: &DrawDoc) -> Result<Option<drawing::Look>, EngineError> {
    let given = |key: &str| args.get(key).filter(|v| !v.is_null());
    let bad = |key: &str, why: String| Err(EngineError::new("bad_argument", key, why));
    if doc.frames() == 0 {
        return Ok(None);
    }
    let mut look = drawing::Look { frame: doc.place().1, ..Default::default() };
    if let Some(v) = given("frame") {
        match v.as_u64().map(|n| n as usize).filter(|n| *n < doc.frames()) {
            Some(n) => look.frame = n,
            None => {
                return bad("frame", format!("The picture has frames 0 to {}.", doc.frames() - 1));
            }
        }
    }
    if let Some(v) = given("area") {
        let n: Vec<f64> = v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        let [w, h] = doc.size().map(|v| v as f64);
        let Ok([x, y, aw, ah]) = <[f64; 4]>::try_from(n) else {
            return bad("area", "Four numbers: [left, top, width, height].".into());
        };
        let (l, t) = (x.max(0.0).floor(), y.max(0.0).floor());
        let (r, b) = ((x + aw).min(w).ceil(), (y + ah).min(h).ceil());
        if r <= l || b <= t {
            return bad("area", format!("That is beside the picture, which is {w} by {h}."));
        }
        look.area = Some([l, t, r - l, b - t]);
    }
    look.grid = given("grid").and_then(Value::as_f64).filter(|g| *g > 0.0);
    let asked = ["frame", "area", "grid"].iter().any(|k| given(k).is_some());
    let more = !doc.placed(look.frame).is_empty() || doc.reference(look.frame).is_some();
    let one = doc.frames() == 1 && doc.tile().is_none();
    Ok((asked || more || one).then_some(look))
}

/// One file of an export: its name, the frame it shows, and where it goes.
type Export = (String, Option<usize>, PathBuf);

/// The picture at another size: one file, or one for each frame. Everything
/// is checked here, before anything of the picture is written. `image`: the
/// picture's own .png, written anyway.
fn exports(
    doc: &DrawDoc,
    root: &Path,
    args: &Value,
    image: &str,
) -> Result<Vec<Export>, EngineError> {
    let Some(to) = args.get("export").and_then(Value::as_str).map(str::trim) else {
        return Ok(Vec::new());
    };
    let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
    let long = doc.size().into_iter().max().unwrap_or(1) as f64;
    if !(scale > 0.0 && scale * long <= 8192.0) {
        let most = (8192.0 / long).floor();
        return Err(EngineError::new(
            "bad_argument",
            "scale",
            "The export is at most 8192 pixels long.",
        )
        .fix(format!("Give a scale from 0.1 to {most}.")));
    }
    let asked = args.get("frame").and_then(Value::as_u64).map(|n| n as usize);
    let there = to.replace('\\', "/");
    if there.trim_start_matches("./").eq_ignore_ascii_case(image) {
        if scale == 1.0 && asked.is_none_or(|_| doc.frames() == 1) {
            return Ok(Vec::new());
        }
        let is = format!("{image} is the picture itself, and is written anyway.");
        return Err(EngineError::new("file_exists", "export", is)
            .fix("Give the export another name for another size or one frame."));
    }
    let name = image.rsplit('/').next().unwrap_or(image).trim_end_matches(".png");
    let place = Place::new(root);
    let replace = args.get("replace").and_then(Value::as_bool).unwrap_or(false);
    let one = to.to_lowercase().ends_with(".png");
    let digits = doc.frames().to_string().len().max(2);
    let pics = match (one, asked) {
        (true, Some(f)) => vec![(to.to_string(), Some(f))],
        (true, None) => vec![(to.to_string(), None)],
        (false, _) => (0..doc.frames())
            .map(|f| {
                (format!("{}/{name}-{:0digits$}.png", to.trim_end_matches('/'), f + 1), Some(f))
            })
            .collect(),
    };
    let file = |(n, f): (String, Option<usize>)| {
        let path = place.write(&n, &[".png"], replace).map_err(refused)?;
        Ok((n, f, path))
    };
    pics.into_iter().map(file).collect()
}

fn export(doc: &DrawDoc, args: &Value, all: Vec<Export>) -> Result<Vec<String>, EngineError> {
    let scale = args.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
    for (_, f, path) in &all {
        let pic = match f {
            Some(f) => doc.frame(*f, scale as f32),
            None => sheet::sheet(doc, scale as f32),
        };
        files::store(path, &files::png(&pic).map_err(refused)?).map_err(refused)?;
    }
    Ok(all.into_iter().map(|(n, ..)| n).collect())
}

/// Reads the project's files for draw lists, keeping the last few.
pub fn loader(root: PathBuf) -> Loader {
    type Kept = (Wanted, Option<SystemTime>, Vec<Pic>);
    let kept: Mutex<Vec<Kept>> = Mutex::default();
    Arc::new(move |wanted: &Wanted| {
        let file = match wanted {
            Wanted::Image { file } | Wanted::Model { file, .. } => file,
        };
        let path = inside(&root, file).map_err(|e| e.message)?;
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((.., pics)) = kept.iter().find(|(w, s, _)| w == wanted && *s == stamp) {
            return Ok(pics.clone());
        }
        let pics = match wanted {
            Wanted::Image { .. } => vec![picture(&path)?],
            Wanted::Model { .. } => model(&path, wanted)?,
        };
        kept.retain(|(w, ..)| w != wanted);
        kept.push((wanted.clone(), stamp, pics.clone()));
        if kept.len() > KEPT {
            kept.remove(0);
        }
        Ok(pics)
    })
}

fn picture(path: &Path) -> Result<Pic, String> {
    let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    if w > 8192 || h > 8192 {
        return Err(format!("{w} by {h} pixels are too many."));
    }
    Ok(Pic { w: w as usize, h: h as usize, px: img.pixels().map(|p| p.0).collect() })
}

fn to_linear(v: u8) -> f32 {
    bhippi_texture::preview::to_linear(f32::from(v) / 255.0)
}

/// A rendered pixel, whose colour is darkened by how little it covers, as a
/// straight colour.
fn straight(p: [u8; 4]) -> [u8; 4] {
    let [b, g, r, a] = p;
    if a == 0 || a == 255 {
        return if a == 0 { [0; 4] } else { [r, g, b, a] };
    }
    let cover = f32::from(a) / 255.0;
    let up = |v: u8| {
        let v = bhippi_texture::preview::to_display((to_linear(v) / cover).min(1.0));
        (v * 255.0).round() as u8
    };
    [up(r), up(g), up(b), a]
}

/// A 3D model as sprites: every picture at one scale, the model's feet on
/// the bottom row, its middle in the middle.
fn model(path: &Path, wanted: &Wanted) -> Result<Vec<Pic>, String> {
    let Wanted::Model { size, yaws, pitch, clip, normal, .. } = wanted else {
        return Err("Not a model.".into());
    };
    let model = bhippi_formats::read(path).map_err(|e| e.to_string())?;
    let bounds = model.bounds().ok_or("The model has nothing to draw.")?;
    let times: Vec<Option<(usize, f32)>> = match clip {
        None => vec![None],
        Some((name, count)) => {
            let names: Vec<&str> = model.clips.iter().map(|c| c.name.as_str()).collect();
            let i = names.iter().position(|n| n == name).ok_or_else(|| {
                format!("It has no animation `{name}`; it has: {}.", names.join(", "))
            })?;
            let long = model.clips[i].duration;
            (0..*count).map(|k| Some((i, long * k as f32 / *count as f32))).collect()
        }
    };
    let mut viewer = Viewer::new()?;
    let studio = bhippi_engine::hdri::BUILT_IN[0].0;
    viewer.set_environment(&bhippi_engine::built_in_environment(studio)?);
    viewer.set_model(&model);
    // Drawn big, then averaged down.
    let side = (size[0].max(size[1]) * 4).clamp(512, 2048) as u32;
    let mut view = View::framing(bounds, side, side);
    view.fov = 3f32.to_radians();
    view.frame(bounds);
    if clip.is_some() {
        // Arms and legs reach out of the pose the model rests in.
        view.distance *= 1.5;
    }
    view.pitch = pitch.to_radians();
    view.true_material = model.is_textured();
    (view.transparent, view.bare, view.normals) = (true, true, *normal);
    view.overlays = Default::default();
    let mut big = Vec::new();
    for &yaw in yaws {
        for &pose in &times {
            (view.yaw, view.pose) = (yaw.to_radians(), pose);
            let f = viewer.render(&view)?;
            let px = f.bgra.as_chunks::<4>().0.iter().map(|p| straight(*p)).collect();
            big.push(Pic { w: f.width as usize, h: f.height as usize, px });
        }
    }
    // One cut for all: as wide to the left of the middle as to the right.
    let middle = side as usize / 2;
    let (mut half, mut top, mut bottom) = (1, usize::MAX, 0);
    for [x, y, w, h] in big.iter().filter_map(Pic::bounds) {
        half = half.max(middle.abs_diff(x)).max((x + w).abs_diff(middle));
        (top, bottom) = (top.min(y), bottom.max(y + h));
    }
    if top == usize::MAX {
        return Err("Nothing of the model is seen from there.".into());
    }
    let (cw, ch) = (half * 2, bottom - top);
    let fit = (size[0] as f32 / cw as f32).min(size[1] as f32 / ch as f32);
    let (w, h) = (
        ((cw as f32 * fit).round() as usize).clamp(1, size[0]),
        ((ch as f32 * fit).round() as usize).clamp(1, size[1]),
    );
    Ok(big
        .iter()
        .map(|p| {
            let small = p.cut(middle as i32 - half as i32, top as i32, cw, ch).scaled(w, h);
            let at = [((size[0] - w) / 2) as i32, (size[1] - h) as i32];
            let mut out = Pic::new(size[0], size[1]);
            out.lay(&small, at, 1.0, Default::default());
            out
        })
        .collect())
}

/// The file beside a draw list that ends in `end`.
fn beside(path: &Path, end: &str) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!("{}{end}", &name[..name.len().saturating_sub(SUFFIX.len())]))
}

/// Writes the list and everything made from it; `shown` is the list's path
/// in the project. Returns the project paths written, the sheet first.
pub fn save(doc: &DrawDoc, path: &Path, shown: &str) -> Result<Vec<String>, EngineError> {
    let stem = shown.strip_suffix(SUFFIX).unwrap_or(shown);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| failed(shown, e))?;
    }
    let image = format!("{stem}.png");
    let mut files: Vec<(&str, Vec<u8>)> =
        vec![(".png", sheet::png(&sheet::sheet(doc, 1.0)).map_err(|e| failed(&image, e))?)];
    let [columns, rows] = sheet::grid(doc);
    let extra = [".sheet.json", ".svg"];
    if columns * rows > 1 {
        let text = serde_json::to_string_pretty(&sheet::info(doc, &image))
            .map_err(|e| failed(shown, e))?;
        files.push((extra[0], text.into_bytes()));
    }
    if let Some(svg) = sheet::svg(doc, 0) {
        files.push((extra[1], svg.into_bytes()));
    }
    // One no longer made would tell of an older picture.
    for end in extra.iter().filter(|e| !files.iter().any(|(f, _)| f == *e)) {
        let _ = std::fs::remove_file(beside(path, end));
    }
    for (end, bytes) in &files {
        std::fs::write(beside(path, end), bytes).map_err(|e| failed(&format!("{stem}{end}"), e))?;
    }
    std::fs::write(path, doc.to_text()).map_err(|e| failed(shown, e))?;
    Ok(files.iter().map(|(end, _)| format!("{stem}{end}")).collect())
}

/// `draw_run`, with the last picture kept so the next change is quick.
#[derive(Default)]
pub(crate) struct DrawTools {
    last: Mutex<Option<(PathBuf, DrawDoc)>>,
}

impl DrawTools {
    pub(crate) fn call(&self, root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let shown = need_str(args, "file")?.replace('\\', "/");
        let path = inside(root, &shown)?;
        if !bhippi_draw::is_draw_file(&path) {
            return Err(EngineError::new("bad_name", shown, "A picture's file ends in .draw.txt.")
                .fix("Use a name like assets/sprites/hero.draw.txt."));
        }
        let list = |key: &str| -> Result<Vec<&str>, EngineError> {
            let Some(v) = args.get(key).filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
            let all = v.as_array().and_then(|l| l.iter().map(Value::as_str).collect());
            all.ok_or_else(|| {
                EngineError::new("bad_argument", key, format!("`{key}` must be a list of lines."))
            })
        };
        let (new, map) = (list("commands")?, list("map")?);
        let old = match std::fs::read_to_string(&path) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(EngineError::new("read_failed", shown, e.to_string())),
        };
        if old.is_none() && new.is_empty() {
            return Err(EngineError::new("missing_file", shown, "There is no such picture yet.")
                .fix("Start it with commands: canvas size=[32, 32], then what to draw."));
        }
        if old.is_none() && beside(&path, ".png").exists() {
            return Err(EngineError::new(
                "file_exists",
                shown,
                "A .png with this name is already here, and it was not drawn with draw_run.",
            )
            .fix("Use another name; bring the .png in with `image`."));
        }
        let mut doc = self.load(root, &path, &shown, old.as_deref().unwrap_or(""))?;
        let have = doc.steps();
        let keep = match args.get("keep_steps").filter(|v| !v.is_null()) {
            None => have,
            Some(v) => v.as_u64().map(|n| n as usize).filter(|n| *n <= have).ok_or_else(|| {
                EngineError::new(
                    "bad_argument",
                    "keep_steps",
                    format!("The list has {have} steps."),
                )
                .fix(format!("Give a number from 0 to {have}."))
            })?,
        };
        doc.keep(keep);
        for line in new.iter().flat_map(|l| steps(l)) {
            let step = doc.steps() + 1;
            doc.run(line).map_err(|e| named(&shown, e.at_step(step)))?;
        }
        let look = wanted(args, &doc)?;
        let dry = args.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
        let image = format!("{}.png", shown.strip_suffix(SUFFIX).unwrap_or(&shown));
        let name = image.rsplit('/').next().unwrap_or(&image).to_string();
        let mut files = Vec::new();
        if !dry {
            let more = exports(&doc, root, args, &image)?;
            files = save(&doc, &path, &shown)?;
            files.extend(export(&doc, args, more)?);
        }
        let (facts, problems) = sheet::facts(&doc);
        let mut report = json!({
            "file": shown, "written": !dry, "files": files, "steps": doc.steps(),
            "picture": facts, "problems": problems,
            "use": sheet::info(&doc, &image),
            "next": if problems.is_empty() {
                "Look at the picture. `use` holds the components for a scene entity."
            } else {
                "Fix the problems (keep_steps goes back), then look again."
            },
        });
        let drawn_map = if map.is_empty() { None } else { Some(tilemap(&doc, &map, &image)?) };
        if let Some((component, _)) = &drawn_map {
            report["tilemap"] = component.clone();
        }
        let seen = look.map(|l| drawing::seen(&doc, l));
        for (k, v) in seen.iter().flat_map(|s| &s.facts) {
            report[k] = v.clone();
        }
        let mut out = ok(report);
        for s in seen.iter().flat_map(|s| &s.shown) {
            let raw = s.pic.px.as_flattened().to_vec();
            if let Some(img) = RgbaImage::from_raw(s.pic.w as u32, s.pic.h as u32, raw) {
                show(&mut out, &img, format!("{name}. {}", s.caption))?;
            }
        }
        // A single frame was just shown, larger than in a sheet.
        if doc.frames() != 1 || doc.tile().is_some() {
            let (pic, factor) = enlarged(&doc);
            let [columns, rows] = sheet::grid(&doc);
            let what = match doc.tile() {
                Some(_) => format!("its {} tiles, {columns} in a row", columns * rows),
                None => format!("its {} frames, {columns} in a row", doc.frames()),
            };
            let caption = format!("{name}, {factor} times its size: {what}. The checks are empty.");
            show(&mut out, &on_checks(&pic), caption)?;
        }
        if let Some((_, pic)) = drawn_map {
            show(&mut out, &on_checks(&pic), format!("The map drawn with {name}."))?;
        }
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, doc));
        Ok(out)
    }

    fn load(
        &self,
        root: &Path,
        path: &Path,
        shown: &str,
        text: &str,
    ) -> Result<DrawDoc, EngineError> {
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((p, d)) = last.as_ref()
            && p == path
            && steps(text).eq(steps(&d.to_text()))
        {
            return Ok(d.clone());
        }
        DrawDoc::from_text(text, Some(loader(root.to_path_buf()))).map_err(|e| named(shown, e))
    }
}

/// The `tilemap` component for a map drawn as text, and how it looks.
fn tilemap(doc: &DrawDoc, rows: &[&str], image: &str) -> Result<(Value, Pic), EngineError> {
    let Some(t) = doc.tile().filter(|_| sheet::grid(doc) == [4, 4]) else {
        return Err(EngineError::new("no_tiles", "map", "A map needs the 16 tiles of one ground.")
            .fix("Make them with `autotile` first (engine_docs drawing)."));
    };
    let (w, h, tiles) = tiles::map(rows);
    if w == 0 || w > MAP || h > MAP {
        return Err(EngineError::new(
            "out_of_range",
            "map",
            format!("A map is 1 to {MAP} tiles on each side; this is {w} by {h}."),
        ));
    }
    let set = doc.frame(0, 1.0);
    let mut pic = Pic::new(w * t, h * t);
    for (i, n) in tiles.iter().enumerate().filter(|(_, n)| **n > 0) {
        let n = *n as usize - 1;
        let tile = set.cut(((n % 4) * t) as i32, ((n / 4) * t) as i32, t, t);
        pic.lay(&tile, [((i % w) * t) as i32, ((i / w) * t) as i32], 1.0, Default::default());
    }
    let component = json!({
        "tileset": image, "grid": { "columns": 4, "rows": 4 }, "tile_size": 1.0,
        "width": w, "height": h, "tiles": tiles,
        "solid": (1..=16).collect::<Vec<u32>>(),
    });
    Ok((component, fitted(&pic).0))
}

/// Pixels repeated until the picture is big enough to see, or averaged down.
fn fitted(p: &Pic) -> (Pic, f32) {
    let long = p.w.max(p.h).max(1);
    if long > SHOWN * 2 {
        let f = SHOWN as f32 / long as f32;
        let part = |v: usize| ((v as f32 * f).round() as usize).max(1);
        return (p.scaled(part(p.w), part(p.h)), f);
    }
    let f = (SHOWN as f32 / long as f32).round().max(1.0) as usize;
    (p.scaled(p.w * f, p.h * f), f as f32)
}

fn enlarged(doc: &DrawDoc) -> (Pic, f32) {
    let one = sheet::sheet(doc, 1.0);
    if !doc.is_vector() {
        return fitted(&one);
    }
    // Shapes are drawn again at that size, not enlarged.
    let f = SHOWN as f32 / one.w.max(one.h).max(1) as f32;
    (sheet::sheet(doc, f), (f * 10.0).round() / 10.0)
}

/// On a checkerboard, so empty pixels show as empty.
fn on_checks(p: &Pic) -> RgbaImage {
    RgbaImage::from_fn(p.w as u32, p.h as u32, |x, y| {
        let v = if (x / 8 + y / 8) % 2 == 0 { 120 } else { 140 };
        let top = p.px[y as usize * p.w + x as usize];
        Rgba(bhippi_draw::pic::over([v, v, v, 255], top, 1.0, Default::default()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("bhippi-draw-{name}-{}", std::process::id()));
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

    fn said(o: &ToolOutput) -> Value {
        serde_json::from_str(o.content[0]["text"].as_str().unwrap()).unwrap()
    }

    /// Saves the pictures of an answer when someone wants to look.
    fn keep(o: &ToolOutput, name: &str) {
        use base64::Engine as _;
        let Some(dir) = std::env::var_os("BHIPPI_SHOW") else { return };
        for (i, c) in o.content.iter().filter(|c| c["type"] == "image").enumerate() {
            let data = base64::engine::general_purpose::STANDARD
                .decode(c["data"].as_str().unwrap())
                .unwrap();
            std::fs::write(Path::new(&dir).join(format!("{name}-{i}.png")), data).unwrap();
        }
    }

    /// G3.22: every example of the docs runs, has no problems, and gives the
    /// files and components a game loads.
    #[test]
    fn the_drawing_docs_work() {
        let d = Dir::new("docs");
        let docs = crate::docs::topic("drawing");
        let tools = DrawTools::default();
        for name in ["sprite", "ground", "figure", "icon"] {
            let block = docs.split(&format!("```{name}\n")).nth(1).expect(name);
            let lines: Vec<&str> = block.split("```").next().unwrap().lines().collect();
            let file = format!("assets/sprites/{name}.draw.txt");
            let mut args = json!({ "file": file, "commands": lines });
            if name == "ground" {
                args["map"] =
                    json!(["............", "....###.....", "..######...#", "############"]);
            }
            let out = tools.call(&d.0, &args).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            keep(&out, name);
            let r = said(&out);
            assert_eq!(r["problems"], json!([]), "{name}");
            let image = image::open(d.0.join(format!("assets/sprites/{name}.png"))).unwrap();
            assert!(image.width() > 8);
            assert!(out.content[2]["text"].as_str().unwrap().contains(name));
            match name {
                "sprite" => {
                    let a: bhippi_engine::twod::SpriteAnimation =
                        serde_json::from_value(r["use"]["sprite-animation"].clone()).unwrap();
                    use bhippi_engine::world::SceneComponent as _;
                    a.check().unwrap();
                    let s: bhippi_engine::twod::Sprite =
                        serde_json::from_value(r["use"]["sprite"].clone()).unwrap();
                    s.check().unwrap();
                    assert!(d.0.join("assets/sprites/sprite.sheet.json").is_file());
                }
                "ground" => {
                    use bhippi_engine::world::SceneComponent as _;
                    let t: bhippi_engine::twod::Tilemap =
                        serde_json::from_value(r["tilemap"].clone()).unwrap();
                    t.check().unwrap();
                    assert_eq!(t.solid_boxes().len(), 6, "22 tiles joined into few boxes");
                }
                "figure" => {
                    // Twelve frames, in which the hand goes and the shoulder stays.
                    let clip = &r["use"]["sprite-animation"]["clips"]["wave"];
                    assert_eq!(clip["cells"].as_array().map(Vec::len), Some(12), "{r}");
                    let doc = DrawDoc::from_text(&lines.join("\n"), None).unwrap();
                    let at = |f: usize, part: &str| {
                        let p = doc.placed(f).into_iter().find(|p| p.name == part).unwrap();
                        (p.joint, p.tip.unwrap())
                    };
                    for f in 0..12 {
                        let ((shoulder, elbow), (hangs, _)) = (at(f, "arm"), at(f, "forearm"));
                        let apart = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
                        assert!(
                            apart(shoulder, [150.0, 118.0]) < 0.01 && apart(elbow, hangs) < 0.01,
                            "frame {f}"
                        );
                    }
                    let (a, b) = (at(0, "forearm").1, at(5, "forearm").1);
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 15.0, "{a:?} {b:?}");
                }
                _ => assert!(d.0.join("assets/sprites/icon.svg").is_file()),
            }
        }
    }

    /// Steps back, shows without writing, refuses to take over a picture.
    #[test]
    fn an_agent_goes_back_and_tries_without_writing() {
        let d = Dir::new("agent");
        let t = DrawTools::default();
        let file = "a.draw.txt";
        let run = |v: Value| t.call(&d.0, &v);
        assert_eq!(run(json!({ "file": file })).unwrap_err().code, "missing_file");
        run(json!({ "file": file, "commands": ["canvas size=[8, 8]", "rect at=[0, 0] size=[8, 8] color=#f00", "clear"] })).unwrap();
        let r = said(&run(json!({ "file": file, "keep_steps": 2, "dry_run": true })).unwrap());
        assert_eq!((&r["steps"], &r["written"]), (&json!(2), &json!(false)));
        let list = || std::fs::read_to_string(d.0.join(file)).unwrap();
        assert_eq!(list().lines().count(), 3, "nothing was written");
        let e = run(json!({ "file": file, "keep_steps": 2, "commands": ["rekt"] })).unwrap_err();
        assert_eq!(e.location, "a.draw.txt: step 3: rekt");
        assert_eq!(list().lines().count(), 3);
        run(json!({ "file": file, "keep_steps": 2 })).unwrap();
        assert_eq!(list().lines().count(), 2);
        std::fs::write(d.0.join("b.png"), b"mine").unwrap();
        let e = run(json!({ "file": "b.draw.txt", "commands": ["canvas size=[8, 8]"] }));
        assert_eq!(e.unwrap_err().code, "file_exists");
        assert_eq!(run(json!({ "file": "../a.draw.txt" })).unwrap_err().code, "bad_path");
    }

    /// Media tools plan M13 to M15: a drawing over a picture says how far it
    /// is off it, shows a part of itself, and is written at another size, with
    /// neither the reference nor the rulers in it.
    #[test]
    fn a_drawing_is_checked_against_a_picture_and_written_larger() {
        let d = Dir::new("reference");
        let t = DrawTools::default();
        let run = |v: Value| t.call(&d.0, &v);
        // The picture to draw after: a dark disc on a light ground.
        let there = json!([
            "canvas size=[200, 160] kind=vector",
            "rect at=[0, 0] size=[200, 160] color=#e9e4da",
            "circle center=[110, 70] radius=40 color=#7a3b2e"
        ]);
        run(json!({ "file": "there.draw.txt", "commands": there })).unwrap();
        let lines = |x: f64| {
            json!([
                "canvas size=[200, 160] kind=vector",
                "reference file=there.png",
                format!("circle center=[{x}, 70] radius=40 stroke=#ffd400 width=2")
            ])
        };
        let off = run(json!({ "file": "own.draw.txt", "commands": lines(114.0), "dry_run": true }))
            .unwrap();
        assert!(
            (said(&off)["against_reference"]["outlines_off_px"]["worst"].as_f64().unwrap() - 4.0)
                .abs()
                < 0.5,
            "{}",
            said(&off)
        );
        let out = run(json!({ "file": "own.draw.txt", "commands": lines(110.0), "export": "big.png", "scale": 3 })).unwrap();
        keep(&out, "reference");
        let r = said(&out);
        assert!(r["against_reference"]["outlines_off_px"]["mean"].as_f64().unwrap() < 0.2, "{r}");
        assert!(r["files"].as_array().unwrap().contains(&json!("big.png")), "{r}");
        // Three times as large, with only the ring in it.
        let big = image::open(d.0.join("big.png")).unwrap().to_rgba8();
        assert_eq!(big.dimensions(), (600, 480));
        assert_eq!((big.get_pixel(330, 210)[3], big.get_pixel(5, 5)[3]), (0, 0));
        assert_eq!(big.get_pixel(330 + 120, 210).0, [255, 212, 0, 255]);
        // A part, large; and mistakes with a way out.
        let part =
            run(json!({ "file": "own.draw.txt", "area": [140, 60, 20, 20], "grid": 5 })).unwrap();
        assert!(
            part.content
                .iter()
                .any(|c| c["text"].as_str().is_some_and(|t| t.contains("own.png. Frame 0"))),
            "{:?}",
            said(&part)
        );
        let wrong = |v: Value| run(v).unwrap_err();
        assert_eq!(wrong(json!({ "file": "own.draw.txt", "frame": 3 })).location, "frame");
        assert_eq!(
            wrong(json!({ "file": "own.draw.txt", "area": [900, 0, 10, 10] })).location,
            "area"
        );
        // Its own export may be made anew; a file of someone else's stays.
        run(json!({ "file": "own.draw.txt", "export": "big.png" })).unwrap();
        std::fs::write(d.0.join("mine.png"), b"mine").unwrap();
        assert_eq!(
            wrong(json!({ "file": "own.draw.txt", "export": "mine.png" })).code,
            "file_exists"
        );
        assert_eq!(
            wrong(json!({ "file": "own.draw.txt", "export": "x.png", "scale": 100 })).location,
            "scale"
        );
        assert!(!d.0.join("x.png").exists());
        // Its own .png as the export is no mistake; and one that is refused
        // leaves nothing behind that the next try falls over.
        let start = json!(["canvas size=[8, 8]", "rect at=[0, 0] size=[8, 8] color=#2255cc"]);
        let ask = |to: &str, scale: u32| json!({ "file": "new.draw.txt", "commands": start, "export": to, "scale": scale });
        assert_eq!(wrong(ask("mine.png", 1)).code, "file_exists");
        assert_eq!(wrong(ask("new.png", 2)).code, "file_exists");
        assert!(!d.0.join("new.draw.txt").exists() && !d.0.join("new.png").exists());
        run(ask("./new.png", 1)).unwrap();
        assert!(d.0.join("new.png").is_file());
        // Each frame as a picture of its own, for a picture maker.
        let more = json!(["frame_add count=2 copy=0"]);
        let r = said(
            &run(json!({ "file": "own.draw.txt", "commands": more, "export": "poses" })).unwrap(),
        );
        assert_eq!(
            r["files"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f.as_str().unwrap().starts_with("poses/own-"))
                .count(),
            3,
            "{r}"
        );
        assert!(d.0.join("poses/own-01.png").is_file());
    }

    /// A 3D model as sprites (G3.21): its feet on the bottom row, every view
    /// at one scale, and a normal map of the same outline.
    #[test]
    fn a_model_becomes_sprites_with_a_normal_map() {
        let d = Dir::new("model");
        let library = crate::library::Library::open(None, None);
        let (pack, item) = library.find("chair").unwrap();
        crate::library::add(&d.0, pack, item, "chair").unwrap();
        let t = DrawTools::default();
        let run = |file: &str, look: &str| {
            let line =
                format!("model file=assets/models/chair.glb yaw=35 pitch=25 turn=8 look={look}");
            let commands = json!(["canvas size=[48, 64]", line]);
            t.call(&d.0, &json!({ "file": file, "commands": commands })).unwrap()
        };
        let color = run("chair.draw.txt", "color");
        keep(&color, "chair");
        let r = said(&color);
        assert_eq!(r["picture"]["frames"], 8);
        let boxes: Vec<[usize; 4]> = serde_json::from_value(r["picture"]["drawn"].clone()).unwrap();
        assert!(boxes.iter().any(|b| b[1] + b[3] == 64), "{boxes:?}");
        assert!(boxes.iter().all(|b| b[3] > 45), "the chair fills its frame: {boxes:?}");
        let normal = run("chair-normal.draw.txt", "normal");
        keep(&normal, "chair-normal");
        assert_eq!(said(&normal)["picture"]["drawn"], r["picture"]["drawn"]);
        let map = image::open(d.0.join("chair-normal.png")).unwrap().to_rgba8();
        let mut off = 0;
        let mut n = 0;
        for p in map.pixels().filter(|p| p.0[3] == 255) {
            let v = [0, 1, 2].map(|k| f32::from(p.0[k]) / 127.5 - 1.0);
            let long = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            n += 1;
            // Pixels where two faces meet are a mean of both.
            off += usize::from((long - 1.0).abs() > 0.1 || v[2] < -0.05);
        }
        assert!(n > 500 && off * 4 < n, "{off} of {n} are no directions");
        let none = DrawDoc::from_text(
            "canvas size=[8, 8]\nmodel file=assets/models/chair.glb clip=walk",
            Some(loader(d.0.clone())),
        );
        assert!(none.unwrap_err().message.contains("no animation"));
    }
}
