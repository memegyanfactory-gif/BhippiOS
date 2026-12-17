//! The clean world the Game pane opens when a folder has no game: the
//! Daylight template (sky, sun, ground) in a folder of Bhippi's own.
//!
//! Nothing is written into the user's folder until they save the game there.
//! What they made before that is kept, one for each folder, and is there
//! again the next time.

use std::path::{Path, PathBuf};

use bhippi_engine::world::EngineError;

use crate::templates;

const TEMPLATE: &str = "daylight";
/// Our notes inside a game, which stay behind.
const OWN: &str = ".bhippi";

fn io(at: &Path) -> impl Fn(std::io::Error) -> EngineError + '_ {
    move |e| EngineError::new("write_failed", at.display().to_string(), e.to_string())
}

/// Where the clean world of `folder` lies inside `base`.
fn place(base: &Path, folder: &Path) -> PathBuf {
    // FNV-1a: the same in every version of Bhippi.
    let hash =
        folder.to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    base.join(format!("{hash:016x}"))
}

/// The clean world of `folder`, made inside `base` the first time.
pub fn open(base: &Path, folder: &Path) -> Result<PathBuf, EngineError> {
    let root = place(base, folder);
    if crate::find::opens(&root) {
        return Ok(root);
    }
    set_aside(&root)?;
    std::fs::create_dir_all(&root).map_err(io(&root))?;
    templates::create(&root, TEMPLATE)?;
    Ok(root)
}

/// Puts a clean world that no longer opens out of the way, so the next
/// [`open`] makes a new one. What was in it is kept beside it.
pub fn set_aside(root: &Path) -> Result<(), EngineError> {
    if !root.exists() {
        return Ok(());
    }
    let free = (1..1000)
        .map(|n| root.with_extension(format!("old-{n}")))
        .find(|p| !p.exists())
        .ok_or_else(|| EngineError::new("exists", root.display().to_string(), "No free name."))?;
    std::fs::rename(root, free).map_err(io(root))
}

/// Every file of a game, without our notes.
fn files(root: &Path) -> Vec<PathBuf> {
    let (mut out, mut stack) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(rel) = stack.pop() {
        for e in std::fs::read_dir(root.join(&rel)).into_iter().flatten().flatten() {
            let name = e.file_name();
            if rel.as_os_str().is_empty() && name == OWN {
                continue;
            }
            let child = rel.join(name);
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(child),
                Ok(t) if t.is_file() => out.push(child),
                _ => {}
            }
        }
    }
    out
}

/// Whether the user made something in it.
pub fn edited(root: &Path) -> bool {
    let Some(t) = templates::find(TEMPLATE) else { return true };
    files(root).len() != t.files.len()
        || t.files.iter().any(|(rel, text)| {
            std::fs::read_to_string(root.join(rel)).map_or(true, |now| now != *text)
        })
}

/// Saves the clean world `root` as a game of `folder`: in it when it is
/// empty, else in a new folder inside it. Nothing there is ever replaced.
/// Returns the game's folder; `root` itself stays.
pub fn keep(root: &Path, folder: &Path) -> Result<PathBuf, EngineError> {
    let mut to = folder.to_path_buf();
    if std::fs::read_dir(folder).map_err(io(folder))?.next().is_some() {
        to = (1..100)
            .map(|n| folder.join(if n == 1 { "game".into() } else { format!("game-{n}") }))
            .find(|p| !p.exists())
            .ok_or_else(|| {
                EngineError::new("exists", "game", "This folder already has many games.")
                    .fix("Choose another folder.")
            })?;
        std::fs::create_dir(&to).map_err(io(&to))?;
    }
    for rel in files(root) {
        let target = to.join(&rel);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(io(dir))?;
        }
        std::fs::copy(root.join(&rel), &target).map_err(io(&target))?;
    }
    // It is called after the folder it was made for.
    let file = to.join("game.json");
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned());
    if let (Ok(text), Some(name)) = (std::fs::read_to_string(&file), name) {
        let named = format!("\"name\": {}", serde_json::Value::from(name));
        std::fs::write(&file, text.replacen("\"name\": \"Daylight\"", &named, 1))
            .map_err(io(&file))?;
    }
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_world_leaves_the_folder_alone_until_it_is_saved() {
        let d = tempfile::tempdir().unwrap();
        let (base, folder) = (d.path().join("data"), d.path().join("my-app"));
        std::fs::create_dir_all(folder.join("game")).unwrap();
        std::fs::write(folder.join("notes.txt"), "keep").unwrap();
        let root = open(&base, &folder).unwrap();
        assert!(root.starts_with(&base) && !edited(&root));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "nothing was written");

        // An edit stays for the next time; another folder has its own.
        let scene = root.join("scenes/main.scene.json");
        let text = std::fs::read_to_string(&scene).unwrap().replace("Ground", "Meadow");
        std::fs::write(&scene, &text).unwrap();
        assert_eq!(open(&base, &folder).unwrap(), root);
        assert!(edited(&root));
        assert!(!edited(&open(&base, d.path()).unwrap()));

        // Saved beside what is there.
        let game = keep(&root, &folder).unwrap();
        assert_eq!(game, folder.join("game-2"));
        assert_eq!(std::fs::read_to_string(game.join("scenes/main.scene.json")).unwrap(), text);
        let file = std::fs::read_to_string(game.join("game.json")).unwrap();
        assert!(file.contains("\"name\": \"my-app\""), "{file}");
        assert_eq!(std::fs::read_to_string(folder.join("notes.txt")).unwrap(), "keep");
        assert_eq!(crate::find::games(&folder), vec![game]);

        // An empty folder becomes the game itself.
        let empty = d.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        assert_eq!(keep(&root, &empty).unwrap(), empty);
        let report = bhippi_engine::files::validate_project(
            &empty,
            &bhippi_engine::registry(),
            &bhippi_engine::files::Migrations::new(),
        );
        assert!(report.is_clean(), "{:?}", report.errors);
    }

    #[test]
    fn a_broken_clean_world_is_made_again_and_the_old_one_kept() {
        let d = tempfile::tempdir().unwrap();
        let root = open(d.path(), Path::new("x")).unwrap();
        std::fs::remove_file(root.join("scenes/main.scene.json")).unwrap();
        assert_eq!(open(d.path(), Path::new("x")).unwrap(), root);
        assert!(!edited(&root));
        assert!(root.with_extension("old-1").join("game.json").is_file());
    }
}
