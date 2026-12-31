//! Windows export (engine plan G2.24): the game as a folder anyone can run
//! without Bhippi installed:
//!
//! ```text
//! <out>\<game-name>\<game-name>.exe   Bhippi's own program, renamed
//! <out>\<game-name>\game\…            the game's files (no tests, plans or docs)
//! ```
//!
//! Started with no arguments next to `game\game.json`, the program plays
//! the game in its own window (the app's standalone mode).

use std::path::{Path, PathBuf};

use bhippi_engine::files::{Migrations, named_elsewhere, validate_project};
use bhippi_engine::world::EngineError;

/// Folders of a project that ship with the game.
const SHIPPED: [&str; 7] = ["scenes", "scripts", "ui", "assets", "materials", "prefabs", "world"];

/// A file name from the game's name: lowercase letters, digits and hyphens.
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() { "game".into() } else { s }
}

fn copy_tree(from: &Path, to: &Path, count: &mut usize) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        // Notes for the running game, and files still being written.
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with(".part") {
            continue;
        }
        if e.file_type()?.is_dir() {
            copy_tree(&src, &dst, count)?;
        } else if !src.to_string_lossy().ends_with(".d.ts") {
            std::fs::copy(&src, &dst)?;
            *count += 1;
        }
    }
    Ok(())
}

/// Where exports go unless asked otherwise: Documents\Bhippi games.
pub fn default_out() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Documents").join("Bhippi games")
}

/// What an export made.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Exported {
    pub folder: PathBuf,
    pub exe: PathBuf,
    pub files: usize,
    pub bytes: u64,
}

/// Exports the project at `root` with `program` (Bhippi's exe) into `out`.
/// Refuses a game that would not run; untidy names and spare files are fine.
pub fn windows(root: &Path, program: &Path, out: &Path) -> Result<Exported, EngineError> {
    let report = validate_project(root, &bhippi_engine::registry(), &Migrations::new());
    let broken = report.broken();
    if !broken.is_empty() {
        let first = broken
            .first()
            .map(|e| format!("{} at {}: {}", e.code, e.location, e.message))
            .unwrap_or_default();
        return Err(EngineError::new(
            "not_valid",
            "game",
            format!("The project has {} problem(s); the first: {first}", broken.len()),
        )
        .fix("Fix them (game_validate), then export again."));
    }
    let game: serde_json::Value = std::fs::read_to_string(root.join("game.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| EngineError::new("no_game", "game.json", "No game.json."))?;
    let name = slug(game.get("name").and_then(|n| n.as_str()).unwrap_or("game"));
    let folder = out.join(&name);
    let data = folder.join("game");
    let fail = |e: std::io::Error| {
        EngineError::new("export_failed", folder.display().to_string(), e.to_string())
    };
    if data.exists() {
        std::fs::remove_dir_all(&data).map_err(fail)?;
    }
    std::fs::create_dir_all(&data).map_err(fail)?;
    let mut files = 0;
    std::fs::copy(root.join("game.json"), data.join("game.json")).map_err(fail)?;
    files += 1;
    for dir in SHIPPED {
        let src = root.join(dir);
        if src.is_dir() {
            copy_tree(&src, &data.join(dir), &mut files).map_err(fail)?;
        }
    }
    for file in named_elsewhere(root) {
        let to = data.join(&file);
        std::fs::create_dir_all(to.parent().unwrap_or(&data)).map_err(fail)?;
        std::fs::copy(root.join(&file), &to).map_err(fail)?;
        files += 1;
    }
    let exe = folder.join(format!("{name}.exe"));
    std::fs::copy(program, &exe).map_err(|e| {
        EngineError::new(
            "export_failed",
            exe.display().to_string(),
            format!("Could not copy the program: {e}"),
        )
        .fix("Close the exported game if it is running, then export again.")
    })?;
    let bytes = walk_size(&folder);
    Ok(Exported { folder, exe, files: files + 1, bytes })
}

fn walk_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| {
                    if e.path().is_dir() {
                        walk_size(&e.path())
                    } else {
                        e.metadata().map(|m| m.len()).unwrap_or(0)
                    }
                })
                .sum()
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_safe_file_names() {
        assert_eq!(slug("Coin Hunt!"), "coin-hunt");
        assert_eq!(slug("  "), "game");
        assert_eq!(slug("Topple 2"), "topple-2");
    }

    /// Folders of the maker's own do not stop an export; what the game names
    /// in them goes along, the rest stays.
    #[test]
    fn folders_of_the_makers_own_do_not_stop_an_export() {
        let root = std::env::temp_dir().join(format!("bhippi-export-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |file: &str, text: &str| {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put(
            "game.json",
            r#"{"version":1,"name":"Own","dimension":"3d","start_scene":"scenes/main.scene.json","targets":["windows"],"engine":"0.1.47"}"#,
        );
        put("scenes/main.scene.json", r#"{"version":1,"entities":[]}"#);
        put("scripts/a.ts", "export const beep = 'sounds/beep.wav';");
        put("sounds/beep.wav", "x");
        put("tools/make.mjs", "x");
        put("assets/models/Spare Car.glb", "x");
        put("program.exe", "x");
        let made = windows(&root, &root.join("program.exe"), &root.join("build")).unwrap();
        let game = made.folder.join("game");
        assert!(game.join("sounds/beep.wav").is_file() && !game.join("tools").exists());
        windows(&root, &root.join("program.exe"), &root.join("build")).expect("and once more");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_template_exports_with_its_files_and_no_tests() {
        let base = std::env::temp_dir().join(format!("bhippi-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("project");
        std::fs::create_dir_all(&root).unwrap();
        crate::templates::create(&root, "top-down").unwrap();
        let program = base.join("fake.exe");
        std::fs::write(&program, b"MZ").unwrap();
        let e = windows(&root, &program, &base.join("out")).unwrap();
        assert!(
            e.exe.ends_with("coin-hunt/coin-hunt.exe")
                || e.exe.ends_with("coin-hunt\\coin-hunt.exe")
        );
        assert!(e.folder.join("game/game.json").is_file());
        assert!(e.folder.join("game/assets/tiles/tiles.png").is_file());
        assert!(!e.folder.join("game/tests").exists(), "tests stay behind");
        std::fs::remove_dir_all(base).ok();
    }
}
