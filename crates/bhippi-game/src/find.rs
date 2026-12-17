//! Finds the games of a folder: the folder itself, or the folders inside it
//! (an app with a game in `game/`, an agent that made one in a subfolder).

use std::path::{Path, PathBuf};

/// How deep below the folder a game is looked for.
const DEPTH: usize = 3;
/// Folders looked into at most, so a huge project stays cheap.
const FOLDERS: usize = 1500;
/// Never looked into: packages and build output.
const SKIP: [&str; 10] =
    ["node_modules", "target", "dist", "build", "out", "export", "vendor", "venv", "Pods", "bin"];

/// Whether `folder/game.json` is a Bhippi game's: other programs have files
/// of that name too.
pub fn is_game(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join("game.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|v| v["start_scene"].is_string())
}

/// Whether there is something to open: a `game.json` whose start scene is
/// there. A file that cannot be read counts too, for its error must be seen.
pub fn opens(folder: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(folder.join("game.json")) else { return false };
    serde_json::from_str::<serde_json::Value>(&text).map_or(true, |v| {
        v["start_scene"].as_str().is_some_and(|s| !s.is_empty() && folder.join(s).is_file())
    })
}

/// The games in `folder`, the nearest first. A game at the root is the only
/// one: what lies inside it belongs to it. One without its start scene is
/// only the answer when there is no other.
pub fn games(folder: &Path) -> Vec<PathBuf> {
    let root = folder.join("game.json").is_file();
    if root && opens(folder) {
        return vec![folder.to_path_buf()];
    }
    let mut found = inside(folder);
    if root && found.is_empty() {
        found.push(folder.to_path_buf());
    }
    found
}

fn inside(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut level = vec![folder.to_path_buf()];
    let mut seen = 0;
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for dir in level {
            seen += 1;
            if seen > FOLDERS {
                return found;
            }
            let mut inside: Vec<PathBuf> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    !name.starts_with('.') && !SKIP.contains(&name.as_str())
                })
                .map(|e| e.path())
                .collect();
            inside.sort();
            for child in inside {
                if is_game(&child) {
                    found.push(child);
                } else {
                    next.push(child);
                }
            }
        }
        level = next;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_found_at_the_root_or_inside_and_others_are_not() {
        let d = std::env::temp_dir().join(format!("bhippi-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |rel: &str, text: &str| {
            let p = d.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        put("package.json", "{}");
        assert!(games(&d).is_empty());
        // Another program's game.json, and one inside packages.
        put("public/logos/game.json", r#"{"v":"5.5"}"#);
        put("node_modules/x/game.json", r#"{"start_scene":"a"}"#);
        assert!(games(&d).is_empty());
        put("apps/camp/game.json", r#"{"start_scene":"scenes/main.scene.json"}"#);
        put("game/game.json", r#"{"start_scene":"scenes/main.scene.json"}"#);
        assert_eq!(games(&d), vec![d.join("game"), d.join("apps").join("camp")]);
        // At the root it is the one game, even while its file is half written.
        put("game.json", "{");
        assert_eq!(games(&d), vec![d.clone()]);
        assert!(opens(&d), "its error is shown");
        // Without its start scene it opens nothing, and one inside goes first.
        put("game.json", r#"{"start_scene":"scenes/main.scene.json"}"#);
        assert!(!opens(&d));
        assert_eq!(games(&d).len(), 2);
        std::fs::remove_dir_all(d.join("game")).unwrap();
        std::fs::remove_dir_all(d.join("apps")).unwrap();
        assert_eq!(games(&d), vec![d.clone()]);
        put("scenes/main.scene.json", "{}");
        assert!(opens(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
