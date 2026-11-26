//! The pets there are: those built into the app and those the user
//! imported into `<data dir>/pets/<id>/`.

use std::path::{Path, PathBuf};

use crate::manifest::Manifest;
use crate::sprite::{Embedded, Image, Pet};

#[allow(clippy::type_complexity)]
mod builtin {
    include!(concat!(env!("OUT_DIR"), "/builtin_pets.rs"));
}

/// User pets' ids start with this.
pub const USER_PREFIX: &str = "my-";

/// A pet in the picker.
#[derive(Debug, Clone, PartialEq)]
pub struct PetInfo {
    pub id: String,
    pub name: String,
    /// "animal", "character" or "custom".
    pub kind: String,
    pub personality: crate::Personality,
    pub builtin: bool,
}

/// The folder imported pets live in.
pub fn user_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("pets")
}

/// Built-in pets, animals first.
pub fn builtin() -> Vec<PetInfo> {
    let mut out: Vec<PetInfo> = builtin::BUILTIN
        .iter()
        .filter_map(|(id, files)| {
            let json = Embedded(files).read_json()?;
            let m = Manifest::parse(&json).ok()?;
            Some(PetInfo {
                id: id.to_string(),
                name: m.name,
                kind: m.kind,
                personality: m.personality,
                builtin: true,
            })
        })
        .collect();
    out.sort_by_key(|p| (p.kind != "animal", ORDER.iter().position(|o| *o == p.id).unwrap_or(99)));
    out
}

/// The order the animals are shown in.
const ORDER: [&str; 10] =
    ["shiba", "tabby", "fox", "panda", "penguin", "owl", "dolphin", "lion", "elephant", "dragon"];

impl Embedded {
    fn read_json(&self) -> Option<String> {
        use crate::sprite::PetSource;
        self.read("pet.json").map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

/// Every pet: built in, then the user's own.
pub fn all(data_dir: Option<&Path>) -> Vec<PetInfo> {
    let mut out = builtin();
    if let Some(dir) = data_dir {
        out.extend(user_pets(dir));
    }
    out
}

pub fn user_pets(data_dir: &Path) -> Vec<PetInfo> {
    let Ok(entries) = std::fs::read_dir(user_dir(data_dir)) else { return Vec::new() };
    let mut out: Vec<PetInfo> = entries
        .flatten()
        .filter_map(|e| {
            let folder = e.file_name().to_string_lossy().to_string();
            let json = std::fs::read_to_string(e.path().join("pet.json")).ok()?;
            let m = Manifest::parse(&json).ok()?;
            Some(PetInfo {
                id: format!("{USER_PREFIX}{folder}"),
                name: m.name,
                kind: "custom".into(),
                personality: m.personality,
                builtin: false,
            })
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// Loads a pet by id (a built-in one, or `my-<folder>`).
pub fn load(id: &str, data_dir: Option<&Path>) -> Result<Pet, String> {
    if let Some(folder) = id.strip_prefix(USER_PREFIX) {
        let dir = data_dir.ok_or("no data folder")?;
        if folder.contains(['/', '\\']) || folder.contains("..") {
            return Err("bad pet id".into());
        }
        return Pet::load(&user_dir(dir).join(folder));
    }
    let (_, files) = builtin::BUILTIN
        .iter()
        .find(|(bid, _)| *bid == id)
        .ok_or_else(|| format!("there is no pet \"{id}\""))?;
    Pet::load(&Embedded(files))
}

/// A pet's idle frames (for the picker), at 1×.
pub fn idle_frames(pet: &Pet) -> (Vec<Image>, f32) {
    let (name, strip) = pet.strip("idle");
    let fps = pet.manifest.animations.get(name).map_or(6., |a| a.fps);
    (strip.frames.clone(), fps)
}

/// A folder name from a pet's name: lowercase letters, digits and dashes.
fn slug(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "pet".into() } else { s.chars().take(40).collect() }
}

/// A free folder for `name` under the user pets.
fn free_folder(data_dir: &Path, name: &str) -> PathBuf {
    let root = user_dir(data_dir);
    let base = slug(name);
    let mut n = 1;
    loop {
        let folder = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        let path = root.join(&folder);
        if !path.exists() {
            return path;
        }
        n += 1;
    }
}

/// Imports a folder with a `pet.json` and its strips; returns the new id.
pub fn import_folder(src: &Path, data_dir: &Path) -> Result<String, String> {
    let pet = Pet::load(&src.to_path_buf())?;
    let m = &pet.manifest;
    let name = if m.name.trim().is_empty() {
        src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        m.name.clone()
    };
    let dest = free_folder(data_dir, &name);
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let mut files: Vec<&str> = m.animations.values().map(|a| a.file.as_str()).collect();
    files.extend(m.effects.values().filter_map(|e| e.file.as_deref()));
    files.push("pet.json");
    files.sort();
    files.dedup();
    for file in files {
        if file.contains(['/', '\\']) || file.contains("..") {
            continue;
        }
        let from = src.join(file);
        if from.is_file() {
            std::fs::copy(&from, dest.join(file)).map_err(|e| format!("{file}: {e}"))?;
        }
    }
    Ok(format!("{USER_PREFIX}{}", dest.file_name().unwrap_or_default().to_string_lossy()))
}

/// Imports one PNG strip of `frames` frames as a pet that plays it for
/// everything; returns the new id.
pub fn import_strip(png: &Path, frames: u32, data_dir: &Path) -> Result<String, String> {
    let bytes = std::fs::read(png).map_err(|e| e.to_string())?;
    let img = Image::decode_png(&bytes)?;
    let frames = frames.max(1);
    if img.w < frames || img.w % frames != 0 {
        return Err(format!("a {} px wide strip cannot be cut into {frames} frames", img.w));
    }
    let (fw, fh) = (img.w / frames, img.h);
    if fw > 512 || fh > 512 {
        return Err("frames larger than 512 px are not supported".into());
    }
    let name = png.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or("Pet".into());
    let dest = free_folder(data_dir, &name);
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    std::fs::write(dest.join("strip.png"), &bytes).map_err(|e| e.to_string())?;
    let json = serde_json::json!({
        "id": dest.file_name().unwrap_or_default().to_string_lossy(),
        "name": name,
        "kind": "custom",
        "personality": "playful",
        "size": [fw, fh],
        "anchor": [fw as f32 / 2., fh as f32 - 1.],
        "facing": "right",
        "animations": {
            "idle": { "file": "strip.png", "frames": frames, "fps": 8, "loop": true },
            "walk": { "file": "strip.png", "frames": frames, "fps": 10, "loop": true },
        },
        "signature": [],
        "effects": {},
    });
    let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
    std::fs::write(dest.join("pet.json"), text).map_err(|e| e.to_string())?;
    Ok(format!("{USER_PREFIX}{}", dest.file_name().unwrap_or_default().to_string_lossy()))
}

/// The frame count a strip probably has: square frames.
pub fn guess_frames(png: &Path) -> Option<u32> {
    let img = Image::decode_png(&std::fs::read(png).ok()?).ok()?;
    (img.h > 0 && img.w % img.h == 0).then_some(img.w / img.h)
}

/// Removes an imported pet.
pub fn remove_user_pet(id: &str, data_dir: &Path) -> Result<(), String> {
    let folder = id.strip_prefix(USER_PREFIX).ok_or("not an imported pet")?;
    if folder.is_empty() || folder.contains(['/', '\\']) || folder.contains("..") {
        return Err("bad pet id".into());
    }
    std::fs::remove_dir_all(user_dir(data_dir).join(folder)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprite::tests::png;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bhippi-pets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn every_builtin_pet_loads() {
        for info in builtin() {
            let pet = load(&info.id, None).unwrap_or_else(|e| panic!("{}: {e}", info.id));
            assert!(pet.problems.is_empty(), "{}: {:?}", info.id, pet.problems);
            assert!(pet.anims.contains_key("idle"), "{}", info.id);
            let (frames, fps) = idle_frames(&pet);
            assert!(!frames.is_empty() && fps > 0.);
            assert!(frames.iter().any(|f| !f.is_blank()), "{} idle is blank", info.id);
        }
        assert!(load("no-such-pet", None).is_err());
    }

    #[test]
    fn imports_a_strip_and_a_folder() {
        let data = temp("import");
        let strip = data.join("Blob Cat.png");
        std::fs::write(&strip, png(64, 16, |x, _| [x as u8 * 4, 0, 0, 255])).unwrap();
        assert_eq!(guess_frames(&strip), Some(4));
        assert!(import_strip(&strip, 3, &data).is_err());
        let id = import_strip(&strip, 4, &data).unwrap();
        assert_eq!(id, "my-blob-cat");
        let pet = load(&id, Some(&data)).unwrap();
        assert_eq!(pet.size(), [16, 16]);
        assert_eq!(pet.strip("sleep").0, "idle");
        // Importing that folder again makes a second copy.
        let again = import_folder(&user_dir(&data).join("blob-cat"), &data).unwrap();
        assert_eq!(again, "my-blob-cat-2");
        let mine = user_pets(&data);
        assert_eq!(mine.len(), 2);
        assert!(mine.iter().all(|p| !p.builtin && p.kind == "custom"));
        remove_user_pet(&again, &data).unwrap();
        assert_eq!(user_pets(&data).len(), 1);
        assert!(load("my-../x", Some(&data)).is_err());
        assert!(import_folder(&data.join("nothing"), &data).is_err());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Blob Cat!"), "blob-cat");
        assert_eq!(slug("..."), "pet");
    }
}
