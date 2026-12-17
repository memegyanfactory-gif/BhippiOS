//! Moving the files of a game around, for the Content panel: rename,
//! duplicate, delete and new folders. A model moves with the lists it is
//! made from, files that name a renamed one are changed with it, and what is
//! still used is not deleted. Deleted files are kept in the project's
//! `.bhippi/removed` folder, so it can be undone.

use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use bhippi_engine::files::project_files;

use crate::content::{ENDINGS, MADE_FROM};

/// Files with their own place and rules.
fn fixed(path: &str) -> bool {
    matches!(path, "game.json" | "plan.json" | "PLAN.md") || path.starts_with("tests/")
}

fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    let plain = p.components().all(|c| matches!(c, Component::Normal(_)));
    if path.is_empty() || !plain || path.contains(['\\', ':']) {
        return Err(format!("{path} is not a place in the project."));
    }
    Ok(root.join(p))
}

fn good_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let odd = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    if name.is_empty() {
        return Err("Type a name.".into());
    }
    if name.contains(odd) || name.starts_with('.') || name.ends_with('.') {
        return Err(
            "A name cannot start or end with a dot or have any of < > : \" / \\ | ? *".into()
        );
    }
    Ok(name)
}

/// A path without its ending, and the endings of the files that go together.
fn family(root: &Path, path: &str) -> (String, Vec<String>) {
    let model = path.starts_with("assets/models/");
    let made = MADE_FROM.iter().find(|e| path.ends_with(*e)).filter(|_| model);
    if let Some(stem) = path.strip_suffix(".glb").or(made.and_then(|e| path.strip_suffix(e))) {
        let all = std::iter::once(".glb").chain(MADE_FROM);
        let there = all.filter(|e| root.join(format!("{stem}{e}")).is_file());
        return (stem.to_string(), there.map(str::to_string).collect());
    }
    let ending = ENDINGS.iter().find(|e| path.ends_with(*e)).map(|e| e.to_string());
    let file = path.rsplit('/').next().unwrap_or(path);
    let ending =
        ending.or_else(|| file.rfind('.').map(|at| file[at..].to_string())).unwrap_or_default();
    (path[..path.len() - ending.len()].to_string(), vec![ending])
}

/// The text files that may name others, with what is in them.
fn texts(root: &Path) -> Vec<(String, String)> {
    project_files(root)
        .into_iter()
        .filter(|f| f.ends_with(".json") || f.ends_with(".ts") || f.ends_with(".txt"))
        .filter_map(|f| Some((f.clone(), std::fs::read_to_string(root.join(&f)).ok()?)))
        .collect()
}

/// The files that name any of `paths`, other than those themselves.
fn users(texts: &[(String, String)], paths: &[String]) -> Vec<String> {
    let names = |text: &str| {
        paths.iter().any(|p| {
            // A script is imported without its ending, from beside it.
            let stem = p.strip_suffix(".ts").and_then(|s| s.rsplit('/').next());
            text.contains(&format!("\"{p}\""))
                || stem.is_some_and(|s| {
                    ["\"", "'"].iter().any(|q| {
                        text.contains(&format!("/{s}{q}")) || text.contains(&format!("/{s}.ts{q}"))
                    })
                })
        })
    };
    texts.iter().filter(|(f, t)| !paths.contains(f) && names(t)).map(|(f, _)| f.clone()).collect()
}

/// Every folder of the project, also the empty ones, with `/`.
pub fn folders(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, at)) = todo.pop() {
        let Ok(list) = std::fs::read_dir(dir) else { continue };
        for e in list.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "target" | "dist")
            {
                continue;
            }
            let path = if at.is_empty() { name } else { format!("{at}/{name}") };
            todo.push((e.path(), path.clone()));
            out.push(path);
        }
    }
    out.sort();
    out
}

/// Makes a folder in `parent` ("" at the root) and returns its path.
pub fn new_folder(root: &Path, parent: &str, name: &str) -> Result<String, String> {
    let name = good_name(name)?;
    let path = if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") };
    let at = inside(root, &path)?;
    if at.exists() {
        return Err(format!("{path} is there already."));
    }
    std::fs::create_dir_all(at).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Gives a file (a model with its lists) a new name and returns its path.
/// Files that name it are changed with it.
pub fn rename(root: &Path, path: &str, name: &str) -> Result<String, String> {
    let name = good_name(name)?;
    inside(root, path)?;
    if fixed(path) {
        return Err("This file keeps its name.".into());
    }
    let (stem, endings) = family(root, path);
    let folder = stem.rsplit_once('/').map_or(String::new(), |(f, _)| format!("{f}/"));
    let to = format!("{folder}{name}");
    let ending = path[stem.len()..].to_string();
    if to == stem {
        return Ok(path.to_string());
    }
    // A change of capitals alone is the same file on Windows.
    let same = to.to_lowercase() == stem.to_lowercase();
    if let Some(e) = endings.iter().find(|e| !same && root.join(format!("{to}{e}")).exists()) {
        return Err(format!("{to}{e} is there already."));
    }
    let texts = texts(root);
    if path.ends_with(".ts") && !users(&texts, &[path.to_string()]).is_empty() {
        return Err("Other scripts import this one. Ask the agent to rename it.".into());
    }
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for e in &endings {
        let (from, at) = (root.join(format!("{stem}{e}")), root.join(format!("{to}{e}")));
        if let Err(why) = std::fs::rename(&from, &at) {
            for (from, at) in moved {
                let _ = std::fs::rename(at, from);
            }
            return Err(format!("It could not be renamed: {why}"));
        }
        moved.push((from, at));
    }
    for (file, text) in texts {
        let mut new = text.clone();
        for e in &endings {
            new = new.replace(&format!("\"{stem}{e}\""), &format!("\"{to}{e}\""));
        }
        if new != text {
            // The file itself may have moved.
            let at = endings
                .iter()
                .find(|e| file == format!("{stem}{e}"))
                .map_or(file.clone(), |e| format!("{to}{e}"));
            write(&root.join(at), &new)?;
        }
    }
    Ok(format!("{to}{ending}"))
}

fn write(at: &Path, text: &str) -> Result<(), String> {
    let beside = at.with_extension("writing");
    std::fs::write(&beside, text)
        .and_then(|()| std::fs::rename(&beside, at))
        .map_err(|e| format!("{} could not be written: {e}", at.display()))
}

/// Copies a file (a model with its lists) beside it and returns the copy.
pub fn duplicate(root: &Path, path: &str) -> Result<String, String> {
    inside(root, path)?;
    if fixed(path) {
        return Err("There is only one of this file.".into());
    }
    let (stem, endings) = family(root, path);
    let base = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let base = base.strip_suffix('-').filter(|b| !b.is_empty() && base != stem).unwrap_or(&stem);
    let free = |n: &u32| endings.iter().all(|e| !root.join(format!("{base}-{n}{e}")).exists());
    let n = (2..10_000).find(free).ok_or("There are too many copies.")?;
    for e in &endings {
        std::fs::copy(root.join(format!("{stem}{e}")), root.join(format!("{base}-{n}{e}")))
            .map_err(|e| format!("It could not be copied: {e}"))?;
    }
    Ok(format!("{base}-{n}{}", &path[stem.len()..]))
}

/// What [`remove`] took away, to bring back.
#[derive(Clone, Debug)]
pub struct Removed {
    kept: PathBuf,
    files: Vec<String>,
}

/// Takes files away, each model with its lists. Refused when something else
/// still names one; the message says what.
pub fn remove(root: &Path, paths: &[String]) -> Result<Removed, String> {
    let mut files: Vec<String> = Vec::new();
    for path in paths {
        inside(root, path)?;
        if fixed(path) {
            return Err(format!("{path} belongs to the game and stays."));
        }
        let (stem, endings) = family(root, path);
        files.extend(endings.iter().map(|e| format!("{stem}{e}")));
    }
    files.sort();
    files.dedup();
    let users = users(&texts(root), &files);
    if let Some(first) = users.first() {
        let more = match users.len() {
            1 => String::new(),
            n => format!(" and {} more", n - 1),
        };
        let what = if paths.len() == 1 { "It is" } else { "Some are" };
        return Err(format!("{what} still used by {first}{more}."));
    }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let kept = root.join(".bhippi/removed").join(now.as_millis().to_string());
    let done = Removed { kept, files };
    if let Err(why) = carry(root, &done.kept, &done.files) {
        return Err(format!("It could not be deleted: {why}"));
    }
    Ok(done)
}

/// Brings back what was removed.
pub fn restore(root: &Path, removed: &Removed) -> Result<(), String> {
    if let Some(f) = removed.files.iter().find(|f| root.join(f).exists()) {
        return Err(format!("{f} is there again already."));
    }
    carry(&removed.kept, root, &removed.files).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&removed.kept);
    Ok(())
}

/// Moves files from one folder to another: all, or none.
fn carry(from: &Path, to: &Path, files: &[String]) -> std::io::Result<()> {
    let mut moved: Vec<&String> = Vec::new();
    let mut run = || {
        for f in files {
            let at = to.join(f);
            std::fs::create_dir_all(at.parent().unwrap_or(to))?;
            std::fs::rename(from.join(f), at)?;
            moved.push(f);
        }
        Ok(())
    };
    let result = run();
    if result.is_err() {
        for f in moved {
            let _ = std::fs::rename(to.join(f), from.join(f));
        }
    }
    result
}

/// Takes an empty folder away.
pub fn remove_folder(root: &Path, path: &str) -> Result<(), String> {
    let at = inside(root, path)?;
    std::fs::remove_dir(at).map_err(|_| "Only an empty folder can be deleted.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let put = |path: &str, text: &str| {
            let at = dir.path().join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        };
        put("game.json", r#"{"main": "scenes/main.scene.json"}"#);
        put("scenes/main.scene.json", r#"{"model": "assets/models/crate.glb"}"#);
        put("assets/models/crate.glb", "glb");
        put("assets/models/crate.model.txt", "box");
        put("assets/models/crate-old.glb", "old");
        put("scripts/a.ts", "import { b } from './b';");
        put("scripts/b.ts", "export const b = 1;");
        put("tests/one.test.ts", "");
        dir
    }

    #[test]
    fn a_renamed_model_takes_its_lists_and_its_names_along() {
        let dir = project();
        let root = dir.path();
        let to = rename(root, "assets/models/crate.glb", "box").unwrap();
        assert_eq!(to, "assets/models/box.glb");
        assert!(root.join("assets/models/box.model.txt").is_file());
        assert!(!root.join("assets/models/crate.glb").exists());
        assert!(root.join("assets/models/crate-old.glb").is_file());
        let scene = std::fs::read_to_string(root.join("scenes/main.scene.json")).unwrap();
        assert_eq!(scene, r#"{"model": "assets/models/box.glb"}"#);
        // A level keeps its ending, and the game still starts with it.
        let to = rename(root, "scenes/main.scene.json", "camp").unwrap();
        assert_eq!(to, "scenes/camp.scene.json");
        let game = std::fs::read_to_string(root.join("game.json")).unwrap();
        assert!(game.contains("scenes/camp.scene.json"), "{game}");
    }

    #[test]
    fn bad_renames_change_nothing() {
        let dir = project();
        let root = dir.path();
        let model = "assets/models/crate.glb";
        for name in ["", " ", "a/b", "..", "x?", "crate-old"] {
            assert!(rename(root, model, name).is_err(), "{name:?}");
        }
        assert!(rename(root, "../outside.glb", "x").is_err());
        assert!(rename(root, "game.json", "x").is_err());
        assert!(rename(root, "tests/one.test.ts", "x").is_err());
        assert!(rename(root, "scripts/b.ts", "c").unwrap_err().contains("import"));
        assert!(root.join(model).is_file() && root.join("scripts/b.ts").is_file());
    }

    #[test]
    fn what_is_used_stays_and_the_rest_comes_back() {
        let dir = project();
        let root = dir.path();
        let used = remove(root, &["assets/models/crate.glb".into()]).unwrap_err();
        assert!(used.contains("scenes/main.scene.json"), "{used}");
        let gone = remove(root, &["assets/models/crate-old.glb".into()]).unwrap();
        assert!(!root.join("assets/models/crate-old.glb").exists());
        restore(root, &gone).unwrap();
        let back = std::fs::read_to_string(root.join("assets/models/crate-old.glb")).unwrap();
        assert_eq!(back, "old");
    }

    #[test]
    fn copies_and_folders() {
        let dir = project();
        let root = dir.path();
        assert_eq!(
            duplicate(root, "assets/models/crate.glb").unwrap(),
            "assets/models/crate-2.glb"
        );
        assert!(root.join("assets/models/crate-2.model.txt").is_file());
        let again = duplicate(root, "assets/models/crate-2.glb").unwrap();
        assert_eq!(again, "assets/models/crate-3.glb");
        assert_eq!(new_folder(root, "assets", "props").unwrap(), "assets/props");
        assert!(new_folder(root, "assets", "props").is_err());
        assert!(folders(root).contains(&"assets/props".to_string()));
        remove_folder(root, "assets/props").unwrap();
        assert!(remove_folder(root, "assets").is_err());
    }
}
