//! `character_make` (engine plan G3.42): people from named settings, for any
//! provider's agent. The settings are kept beside the model, so a later call
//! changes only what it names.

use std::path::Path;

use bhippi_character::{Settings, Wrong};
use bhippi_engine::viewer::{View, Viewer};
use bhippi_engine::world::{EngineError, did_you_mean};
use bhippi_formats::Model;
use bhippi_mcp::rpc::{ToolOutput, tool_def as tool};
use image::{RgbaImage, imageops};
use serde_json::{Map, Value, json};

use crate::agent::{inside, need_str, ok};
use crate::asset_tools::{show, studio_viewer};

pub(crate) const FILE: &str = ".character.json";
/// Pixels per picture.
const SIDE: u32 = 512;
const VIEWS: [&str; 8] =
    ["body", "back", "face", "three-quarter", "side", "mouth", "hand", "expressions"];
/// What the view `expressions` shows, row by row.
const TRIED: [&str; 4] = ["smile", "angry", "surprised", "eyes-closed"];
/// Arguments that are about the call, not the person.
const CALL: [&str; 5] = ["file", "pieces", "views", "pose", "dry_run"];

pub(crate) fn definitions() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let n = |d: &str| json!({ "type": "number", "description": d });
    let yes = |d: &str| json!({ "type": "boolean", "description": d });
    let list =
        |d: &str| json!({ "type": "array", "items": { "type": "string" }, "description": d });
    vec![tool(
        "character_make",
        "Makes a realistic adult from named settings: body, eyes, teeth, tongue, brows, lashes, hair, beard and each garment as separate pieces on one skeleton, with 52 face keys and the clips idle, walk, run, wave, nod, talk and say. Writes a .glb, returns pictures, and names faults with the setting that mends each. Called again with the same file it changes only the settings given. Read engine_docs `characters` first.",
        json!({
            "file": s("assets/characters/ada.character.json"),
            "gender": s("female or male"),
            "age": n("18 to 90"),
            "height_m": n("1.3 to 2.3"),
            "muscle": n("0 to 1; 0.5 is average"),
            "weight": n("0 to 1; 0.5 is average"),
            "features": json!({ "type": "array", "items": { "type": "number" }, "description": "Shares of African, Asian and European features: [1, 0, 0]" }),
            "skin": s("A tone (porcelain, fair, light, medium, olive, tan, brown, dark, deep) or #rrggbb"),
            "lips": s("#rrggbb"),
            "freckles": n("0 to 1"),
            "eyes": s("brown, dark-brown, hazel, amber, green, blue, grey or #rrggbb"),
            "hair": s("A style by name; engine_docs `characters` lists them"),
            "hair_color": s("A colour by name or #rrggbb"),
            "hair_length": n("0.3 to 2 times the style's own"),
            "beard": s("none, stubble, short or full"),
            "brows": n("0 to 2"),
            "lashes": n("0 to 2"),
            "expression": s("neutral, smile, laugh, sad, angry, surprised, eyes-closed or wink"),
            "clothes": list("Every garment worn, each with a colour if wanted: \"t-shirt #aa3322\""),
            "shapes": list("Face and body sliders: \"nose-hump=0.4\"; 0 takes one back. engine_docs `character-shapes` lists them"),
            "face": n("A number: each gives another natural face (0: the plain average). shapes come on top"),
            "uneven": n("How much the two sides of the face differ, 0 to 1 (0.35)"),
            "say": s("A line to speak, made into the clip `say`"),
            "seed": n("Another number, other strands"),
            "detail": n("0.2 to 3 times the strands of hair: 0.3 for phones"),
            "texture": n("Skin picture in pixels, 256 to 4096 (2048)"),
            "rig": yes("false: a still figure without bones"),
            "pieces": yes("Also write each piece as its own .glb, in a folder beside it"),
            "views": list("Pictures to return: body, back, face, three-quarter, side, mouth, hand, expressions (body and face)"),
            "pose": s("Draw them in a clip at a time: \"walk 0.3\""),
            "dry_run": yes("Only check the settings"),
        }),
        &["file"],
    )]
}

fn wrong(w: Wrong) -> EngineError {
    let near = did_you_mean(&w.value, w.known.iter().map(String::as_str));
    let e = EngineError::new("bad_setting", w.setting, w.message).suggest(near);
    match w.known.len() {
        0 => e,
        1..=30 => e.fix(format!("Known: {}.", w.known.join(", "))),
        _ => e.fix("engine_docs `character-shapes` lists every one."),
    }
}

fn failed(file: &str, e: impl std::fmt::Display) -> EngineError {
    EngineError::new("write_failed", file, e.to_string())
}

/// `"nose-hump=0.4"`.
fn slider(text: &Value) -> Result<(String, f64), EngineError> {
    let pair = text.as_str().and_then(|t| t.split_once('='));
    pair.and_then(|(name, v)| Some((name.trim().to_string(), v.trim().parse().ok()?))).ok_or_else(
        || {
            EngineError::new("bad_argument", "shapes", format!("{text} is not a slider."))
                .fix("Write each as text: \"nose-hump=0.4\".")
        },
    )
}

/// What was there, with what the call names changed.
fn merged(old: Option<&str>, args: &Value, file: &str) -> Result<Settings, EngineError> {
    let old: Settings = match old {
        Some(t) => serde_json::from_str(t)
            .map_err(|e| EngineError::new("bad_file", file, e.to_string()))?,
        None => Settings::default(),
    };
    let mut all = serde_json::to_value(&old).map_err(|e| failed(file, e))?;
    let empty = Map::new();
    if let Some(now) = all.as_object_mut() {
        for (key, value) in args.as_object().unwrap_or(&empty) {
            if CALL.contains(&key.as_str()) || value.is_null() {
                continue;
            }
            if !now.contains_key(key) {
                let near = did_you_mean(key, now.keys().map(String::as_str));
                return Err(EngineError::new(
                    "unknown_setting",
                    key.as_str(),
                    format!("There is no setting `{key}`."),
                )
                .suggest(near));
            }
            if key != "shapes" {
                // Whole numbers also come as 7.0.
                let whole = value.as_f64().filter(|v| v.fract() == 0.0 && *v >= 0.0);
                let value = match whole {
                    Some(v) if matches!(key.as_str(), "seed" | "texture" | "face") => {
                        json!(v as u64)
                    }
                    _ => value.clone(),
                };
                now.insert(key.clone(), value);
                continue;
            }
            let shapes = value.as_array().ok_or_else(|| {
                EngineError::new("bad_argument", "shapes", "`shapes` is a list of text.")
                    .fix("[\"nose-hump=0.4\"]")
            })?;
            for text in shapes {
                let (name, v) = slider(text)?;
                let Some(kept) = now.get_mut("shapes").and_then(Value::as_object_mut) else {
                    continue;
                };
                if v == 0.0 && kept.remove(&name).is_some() {
                    continue;
                }
                kept.insert(name, json!(v));
            }
        }
    }
    let settings: Settings = serde_json::from_value(all)
        .map_err(|e| EngineError::new("bad_argument", file, e.to_string()))?;
    settings.check().map_err(wrong)?;
    Ok(settings)
}

/// The `.glb` of a person whose settings are `text`, for the library.
pub(crate) fn glb_of(name: &str, file: &str, text: &str) -> Result<Vec<u8>, EngineError> {
    let settings = merged(Some(text), &json!({}), file)?;
    let failed = |e: String| EngineError::new("make_failed", file, e);
    bhippi_character::make(&settings).map_err(failed)?.glb(name).map_err(failed)
}

/// Which clip at what time: `"walk 0.3"`.
pub(crate) fn pose_of(text: &str, model: &Model) -> Result<(usize, f32), EngineError> {
    let known = || model.clips.iter().map(|c| c.name.as_str());
    // A clip's own name may have spaces.
    let (name, time) = match known().any(|c| c == text) {
        true => (text, "0"),
        false => text.rsplit_once(' ').unwrap_or((text, "0")),
    };
    let name = name.trim();
    let clip = known().position(|c| c == name).ok_or_else(|| {
        let names = known().collect::<Vec<_>>().join(", ");
        EngineError::new("unknown_clip", "pose", format!("There is no clip `{name}`."))
            .suggest(did_you_mean(name, known()))
            .fix(match names.is_empty() {
                true => "This file has no clips.".to_string(),
                false => format!("Clips: {names}."),
            })
    })?;
    let time = time.trim().parse().map_err(|_| {
        EngineError::new("bad_argument", "pose", format!("`{time}` is not a time in seconds."))
    })?;
    Ok((clip, time))
}

fn pictures(
    model: &Model,
    eye_height: f32,
    views: &[&str],
    pose: Option<(usize, f32)>,
) -> Result<RgbaImage, String> {
    let (lo, hi) = model.bounds().ok_or("the character is empty")?;
    let y = eye_height;
    let mut viewer = studio_viewer()?;
    viewer.set_model(model);
    let mut sheet = RgbaImage::new(SIDE * views.len() as u32, SIDE);
    let draw = |viewer: &mut Viewer, what: &str, side: u32, pose| {
        let (bounds, yaw) = match what {
            "face" => (([-0.07, y - 0.09, -0.02], [0.07, y + 0.07, 0.12]), 0.0),
            "three-quarter" => (([-0.07, y - 0.09, -0.04], [0.07, y + 0.07, 0.11]), 40.0),
            "side" => (([-0.07, y - 0.09, -0.06], [0.07, y + 0.07, 0.1]), 90.0),
            "mouth" => (([-0.022, y - 0.085, 0.06], [0.022, y - 0.045, 0.12]), 0.0),
            "hand" => (([hi[0] - 0.16, y * 0.44, 0.02], [hi[0], y * 0.55, 0.16]), 0.0),
            _ => (
                ([-0.1, lo[1] + 0.2, -0.2], [0.1, hi[1] - 0.2, 0.2]),
                if what == "back" { 180.0 } else { 0.0 },
            ),
        };
        let mut view = View::framing(bounds, side, side);
        (view.yaw, view.pitch) = (f32::to_radians(yaw), 4f32.to_radians());
        view.background = [0.09; 3];
        view.true_material = true;
        view.overlays.gizmo = false;
        view.pose = pose;
        let f = viewer.render(&view)?;
        let rgba = f.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        RgbaImage::from_raw(f.width, f.height, rgba).ok_or("the picture was damaged".to_string())
    };
    for (i, &what) in views.iter().enumerate() {
        let left = i as u32 * SIDE;
        if what != "expressions" {
            let img = draw(&mut viewer, what, SIDE, pose)?;
            imageops::replace(&mut sheet, &img, i64::from(left), 0);
            continue;
        }
        for (n, face) in TRIED.iter().enumerate() {
            let mut moved = model.clone();
            for c in &mut moved.morph_channels {
                let key = bhippi_character::expression_keys(face).iter().find(|k| k.0 == c.name);
                c.weight = key.map_or(0.0, |k| k.1);
            }
            viewer.set_model(&moved);
            let img = draw(&mut viewer, "face", SIDE / 2, None)?;
            let (x, y) = (n as u32 % 2 * SIDE / 2, n as u32 / 2 * SIDE / 2);
            imageops::replace(&mut sheet, &img, i64::from(left + x), i64::from(y));
        }
        viewer.set_model(model);
    }
    Ok(sheet)
}

pub(crate) fn call(root: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
    let file = need_str(args, "file")?;
    let stem = file.strip_suffix(FILE).ok_or_else(|| {
        EngineError::new("bad_name", file, format!("This tool's file ends in {FILE}."))
            .fix(format!("Use a name like assets/characters/ada{FILE}."))
    })?;
    let path = inside(root, file)?;
    let old = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(EngineError::new("read_failed", file, e.to_string())),
    };
    let settings = merged(old.as_deref(), args, file)?;
    let flag = |key: &str| args.get(key).and_then(Value::as_bool).unwrap_or(false);
    if flag("dry_run") {
        return Ok(ok(json!({ "settings": settings, "written": false })));
    }
    let asked: Vec<&str> = args
        .get("views")
        .and_then(Value::as_array)
        .map(|v| v.iter().filter_map(Value::as_str).collect())
        .unwrap_or_else(|| vec!["body", "face"]);
    if let Some(bad) = asked.iter().find(|v| !VIEWS.contains(v)) {
        return Err(EngineError::new("unknown_view", "views", format!("No view `{bad}`."))
            .suggest(did_you_mean(bad, VIEWS))
            .fix(format!("Views: {}.", VIEWS.join(", "))));
    }
    let glb = inside(root, &format!("{stem}.glb"))?;
    if old.is_none() && glb.exists() {
        return Err(EngineError::new(
            "file_exists",
            format!("{stem}.glb"),
            "A model with this name is already here, and it was not made with character_make.",
        )
        .fix("Use another name."));
    }
    let name = stem.rsplit(['/', '\\']).next().unwrap_or(stem);
    let broken = |e: String| EngineError::new("make_failed", file, e);
    let person = bhippi_character::make(&settings).map_err(broken)?;
    let bytes = person.glb(name).map_err(broken)?;
    let model = read_back(&bytes, name)?;
    let pose = match args.get("pose").and_then(Value::as_str) {
        Some(p) => Some(pose_of(p, &model)?),
        None => None,
    };
    // Everything is made and checked: now the files.
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| failed(file, e))?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| failed(file, e))?;
    std::fs::write(&glb, &bytes).map_err(|e| failed(file, e))?;
    std::fs::write(&path, text + "\n").map_err(|e| failed(file, e))?;
    let mut pieces = Vec::new();
    for part in &person.parts {
        let piece = &part.asset.name;
        let mut about = json!({ "name": piece, "triangles": part.asset.indices.len() / 3 });
        if flag("pieces") {
            let shown = format!("{stem}/{piece}.glb");
            let to = inside(root, &shown)?;
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir).map_err(|e| failed(&shown, e))?;
            }
            let bytes = person.piece(part).map_err(broken)?;
            std::fs::write(to, bytes).map_err(|e| failed(&shown, e))?;
            about["file"] = json!(shown);
        }
        pieces.push(about);
    }
    let clips: Vec<Value> =
        person.clips.iter().map(|c| json!({ "name": c.name, "seconds": c.times.last() })).collect();
    let mut out = ok(json!({
        "file": file, "model": format!("{stem}.glb"), "pieces": pieces,
        "bones": person.bones.len(),
        "face_keys": if settings.rig { bhippi_character::face_keys().len() } else { 0 },
        "clips": clips, "faults": person.faults, "settings": settings,
        "source": bhippi_character::SOURCE, "licence": bhippi_character::LICENCE,
    }));
    if !asked.is_empty() {
        let eyes = person.parts.iter().find(|p| p.asset.name == "eyes");
        let points = eyes.map_or(&[][..], |e| &e.asset.positions);
        let y = points.iter().map(|p| p[1]).sum::<f32>() / points.len().max(1) as f32;
        match pictures(&model, y, &asked, pose) {
            Ok(sheet) => show(&mut out, &sheet, asked.join(", "))?,
            Err(e) => {
                out.content.push(json!({ "type": "text", "text": format!("No picture: {e}") }))
            }
        }
    }
    Ok(out)
}

/// The model as every other program will read it.
fn read_back(bytes: &[u8], name: &str) -> Result<Model, EngineError> {
    let e = |e: String| EngineError::new("make_failed", name, e);
    let dir = tempfile::tempdir().map_err(|x| e(x.to_string()))?;
    let path = dir.path().join("character.glb");
    std::fs::write(&path, bytes).map_err(|x| e(x.to_string()))?;
    bhippi_formats::read(&path).map_err(|x| e(x.to_string()))
}

/// The guide on characters, the same for every provider.
pub(crate) fn guide() -> String {
    let words = |mut w: Vec<String>| {
        w.sort();
        w.join(", ")
    };
    let hair: Vec<String> =
        bhippi_character::hairstyles().map(|(n, about)| format!("- {n}: {about}")).collect();
    let clothes: Vec<String> =
        bhippi_character::garments().map(|(n, about)| format!("- {n}: {about}")).collect();
    let visemes: Vec<String> = bhippi_character::visemes()
        .map(|(n, keys)| {
            let keys: Vec<String> = keys.iter().map(|(k, v)| format!("{k} {v}")).collect();
            format!(
                "- {n}: {}",
                if keys.is_empty() { "lips at rest".into() } else { keys.join(", ") }
            )
        })
        .collect();
    let named = |c: &[(&str, &str)]| c.iter().map(|c| c.0).collect::<Vec<_>>().join(", ");
    format!(
        "{GUIDE}\n## Hairstyles\n{}\n\nHair colours: {}\n\n## Garments\n{}\n\n## Face keys (ARKit names, 0 to 1)\n{}\n\n## Mouth shapes of speech\n{}\n\n## Bones\n{}\n",
        hair.join("\n"),
        named(&bhippi_character::HAIR_COLORS),
        clothes.join("\n"),
        words(bhippi_character::face_keys().iter().map(|k| k.to_string()).collect()),
        visemes.join("\n"),
        bhippi_character::bones().unwrap_or_default().join(", "),
    )
}

/// Every slider, by what it shapes.
pub(crate) fn shapes_guide() -> String {
    let groups = bhippi_character::sliders().unwrap_or_default();
    let mut out = String::from(
        "# Shapes of character_make\n\nEach goes from 0 to 1; those marked ± from -1 to 1. Start at 0.2 to 0.4, change two or three at a\ntime and look at the face from the front and the side.\n",
    );
    for (group, names) in groups {
        let names: Vec<String> = names
            .into_iter()
            .map(|n| if bhippi_character::two_way(&n) { format!("{n} ±") } else { n })
            .collect();
        out.push_str(&format!("\n## {group}\n{}\n", names.join(", ")));
    }
    out
}

const GUIDE: &str = "\
# Characters

character_make { file: \"assets/characters/ada.character.json\", hair: \"bob\", age: 34 } makes a person.
The settings stay in that file: call again with only what should change. Adults only (18 and over).

## How a character is taken apart
Each piece is a mesh of its own with its own pictures, on the same skeleton, so any can be hidden,
replaced or taken to another character of the same settings:
- body: skin with the inside of the mouth. Tone, pores, veins, lips and the shadow of a beard are its picture.
- eyes: both balls; each turns on its bone (eye.L, eye.R).
- teeth: single teeth in upper and lower gums. The upper row stays with the head, the lower with the jaw.
- tongue: has its own chain of bones.
- brows, lashes, beard: strands that follow the skin under them.
- hair: strands on the head bone. A shaved or bald head has none.
- one piece per garment, cut to stand off the skin.
`pieces: true` also writes each as its own .glb.

## How to get it right
Change two or three settings, look, name what is wrong, change what mends it; stop when nothing is left.
- `faults` in the answer lists what was measured to be wrong, each with the setting that mends it. Empty is the
  goal, not the end: also look at the pictures.
- Look from the front, from three-quarter and from the side before going on: a face right from one side is often
  wrong from another. Then ask for `expressions` (smile, angry, surprised, eyes closed).
- Start from a number: `face: 7` is a natural face of its own, `face: 8` another. Try a few, keep the nearest,
  then change it with `shapes`. Two people of one game never share a number.
- To follow a photo or drawing go region by region and compare the same region: head outline, brows, eyes
  (width, tilt, distance), nose (front, then side), mouth (width, fullness of each lip), chin and jaw, ears.
  Only then skin, hair and clothes.
| It looks | Change |
|---|---|
| like a doll | uneven 0.4, freckles 0.1 to 0.3, age a few years up, brows 1.1 |
| like everyone else | another `face` number, then nose- and chin- shapes |
| too young or old | age, then head-age |
| angry at rest | eyebrows-angle, mouth-angles=0.2 |
| tired | *-eye-bag down, *-eye-height2 up |
| hair like a helmet | another hair style, hair_length 0.8 to 1.2, detail 1.5 |

## Order of work, with the check for each step
1. Body: gender, age, height_m, muscle, weight, features. Check views body and back against the reference:
   head count, shoulders, hips, hands reaching the middle of the thigh.
2. Face: shapes, two or three at a time (engine_docs `character-shapes`). Check face, three-quarter and side: brow, spacing
   of the eyes, nose from the side, jaw, ears.
3. Skin and eyes: skin, lips, freckles, eyes. Check face: no flat colour, lips apart from the skin.
4. Hair: hair, hair_color, hair_length, brows, lashes, beard. Check face, side and back: the hairline, the
   outline, no skin showing through on top.
5. Clothes: list everything worn. Check body and back, then again with pose \"walk 0.3\": no skin through cloth.
6. Mouth: pose \"talk 0.4\" with view mouth: teeth even, tongue behind them.
7. Movement: pose \"walk 0.3\", \"run 0.2\", \"wave 0.8\". Knees and elbows keep their thickness.

## Moving it
- Clips in the file: idle, walk, run, wave, nod, talk and, with `say`, the line spoken. Play them with the
  Animator component (engine_docs `animation`).
- Faces: set face keys by name; they are named as ARKit names them, so face capture works too. Combine them:
  a real smile is mouthSmile with cheekSquint. Left and right are the character's own.
- In Blender or another program the .glb opens with bones, keys and clips; pose the bones there.
- Speech: go through the mouth shapes below in time with the sounds and let each blend into the next.
";

#[cfg(test)]
mod tests {
    use super::*;

    fn text(out: &ToolOutput) -> Value {
        serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn a_second_call_changes_only_what_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let file = "assets/characters/ada.character.json";
        let first = json!({ "file": file, "hair": "crop", "age": 40, "texture": 256.0, "detail": 0.2,
            "shapes": ["nose-hump=0.4"], "views": [], "pieces": true });
        let out = text(&call(dir.path(), &first).unwrap());
        assert_eq!(out["face_keys"], 52);
        assert!(dir.path().join("assets/characters/ada.glb").is_file());
        assert!(dir.path().join("assets/characters/ada/hair.glb").is_file());
        let second =
            json!({ "file": file, "eyes": "blue", "shapes": ["nose-hump=0"], "dry_run": true });
        let now = &text(&call(dir.path(), &second).unwrap())["settings"];
        assert_eq!((&now["hair"], &now["eyes"]), (&json!("crop"), &json!("blue")));
        assert_eq!((&now["age"], &now["shapes"]), (&json!(40.0), &json!({})));
    }

    #[test]
    fn mistakes_come_back_with_what_was_meant() {
        let dir = tempfile::tempdir().unwrap();
        let bad = |args: Value| {
            let mut all = json!({ "file": "a.character.json" });
            all.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
            let e = call(dir.path(), &all).unwrap_err();
            (e.code, e.did_you_mean.first().cloned().unwrap_or_default())
        };
        assert_eq!(bad(json!({ "hair": "bobb" })), ("bad_setting".into(), "bob".into()));
        assert_eq!(bad(json!({ "hiar": "bob" })), ("unknown_setting".into(), "hair".into()));
        assert_eq!(bad(json!({ "views": ["fce"] })), ("unknown_view".into(), "face".into()));
        assert_eq!(bad(json!({ "shapes": ["nose"] })).0, "bad_argument");
        assert_eq!(bad(json!({ "file": "a.glb" })).0, "bad_name");
        assert_eq!(bad(json!({ "file": "../a.character.json" })).0, "bad_path");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_guide_names_everything_that_can_be_asked_for() {
        let (guide, shapes) = (guide(), shapes_guide());
        for name in bhippi_character::hairstyles().map(|h| h.0) {
            assert!(guide.contains(&format!("- {name}:")), "{name}");
        }
        for key in bhippi_character::face_keys() {
            assert!(guide.contains(key), "{key}");
        }
        assert!(shapes.contains("nose-hump"), "{shapes:.600}");
    }
}
