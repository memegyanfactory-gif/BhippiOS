//! Creating a project from a template (G2.23); the list is in `templates_list.rs`.

use std::path::Path;

use bhippi_engine::world::EngineError;

include!("templates_list.rs");

/// The template with this key.
pub fn find(key: &str) -> Option<&'static Template> {
    ALL.iter().find(|t| t.key == key)
}

/// The editor can start in a general workspace. Keep its unrelated files
/// outside the game layout. Never reuse an existing child directory.
pub fn create_in_folder(folder: &Path, key: &str) -> Result<std::path::PathBuf, EngineError> {
    let template =
        find(key).ok_or_else(|| EngineError::new("unknown_template", key, "Unknown template."))?;
    let io = |e: std::io::Error| EngineError::new("write_failed", key, e.to_string());
    let mut root = folder.to_owned();
    if std::fs::read_dir(folder).map_err(io)?.next().is_some() {
        root = folder.join(template.key);
        std::fs::create_dir(&root)
            .map_err(|e| io(e).fix("Choose another folder for the new game."))?;
    }
    create(&root, key)?;
    Ok(root)
}

/// Writes the template into `root` (which must not hold a game yet) and
/// returns the files written.
pub fn create(root: &Path, key: &str) -> Result<Vec<String>, EngineError> {
    let Some(t) = find(key) else {
        let keys: Vec<String> = ALL.iter().map(|t| t.key.to_string()).collect();
        return Err(EngineError::new("unknown_template", key, "No such template.")
            .suggest(bhippi_engine::world::did_you_mean(key, keys.iter().map(String::as_str)))
            .fix(format!("Pick one of: {}.", keys.join(", "))));
    };
    if root.join("game.json").exists() {
        return Err(EngineError::new("exists", "game.json", "This folder already has a game.")
            .fix("Use an empty folder for a template."));
    }
    // Check every destination before creating even the first file. The
    // selected folder can contain work unrelated to this project.
    for rel in
        t.files.iter().map(|(rel, _)| *rel).chain(t.two_d.then_some("assets/tiles/tiles.png"))
    {
        if root
            .join(rel)
            .try_exists()
            .map_err(|e| EngineError::new("read_failed", rel, e.to_string()))?
        {
            return Err(EngineError::new("exists", rel, format!("{rel} already exists."))
                .fix("Choose an empty project folder."));
        }
    }
    let mut written = Vec::new();
    for (rel, text) in t.files {
        let path = root.join(rel);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| EngineError::new("write_failed", *rel, e.to_string()))?;
        }
        std::fs::write(&path, text)
            .map_err(|e| EngineError::new("write_failed", *rel, e.to_string()))?;
        written.push(rel.to_string());
    }
    if t.two_d {
        let path = root.join("assets").join("tiles").join("tiles.png");
        std::fs::create_dir_all(path.parent().expect("assets"))
            .map_err(|e| EngineError::new("write_failed", "assets", e.to_string()))?;
        tiles().save(&path).map_err(|e| {
            EngineError::new("write_failed", "assets/tiles/tiles.png", e.to_string())
        })?;
        written.push("assets/tiles/tiles.png".into());
    }
    Ok(written)
}

/// Four 16 px cells: ground, platform, the player, a coin.
fn tiles() -> image::RgbaImage {
    image::RgbaImage::from_fn(64, 16, |x, y| {
        let (cell, cx, cy) = (x / 16, (x % 16) as i32, y as i32);
        let edge = cx == 0 || cy == 0 || cx == 15 || cy == 15;
        let px = |r, g, b| image::Rgba([r, g, b, 255]);
        match cell {
            // Ground: soil with a grass top.
            0 if cy < 4 => px(86, 170, 72),
            0 => {
                if (cx + cy) % 5 == 0 {
                    px(110, 74, 46)
                } else {
                    px(128, 88, 56)
                }
            }
            // Platform: stone blocks.
            1 if edge || cy == 8 => px(92, 96, 104),
            1 => px(140, 146, 156),
            // Player: a blue block with eyes.
            2 if (cy == 5 || cy == 6) && (cx == 5 || cx == 10) => px(255, 255, 255),
            2 if edge => px(26, 70, 140),
            2 => px(52, 120, 220),
            // Coin: a gold disc on transparent.
            _ => {
                let d = ((cx * 2 - 15).pow(2) + (cy * 2 - 15).pow(2)) as f32;
                if d < 120.0 {
                    px(250, 200, 40)
                } else if d < 196.0 {
                    px(200, 140, 20)
                } else {
                    image::Rgba([0, 0, 0, 0])
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_project_keeps_unrelated_files_outside_the_game() {
        let d = std::env::temp_dir().join(format!("manual-daylight-{}", std::process::id()));
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("notes.txt"), "keep").unwrap();
        let root = create_in_folder(&d, "daylight").unwrap();
        assert_eq!(root, d.join("daylight"));
        assert!(root.join("game.json").exists());
        assert!(create_in_folder(&d, "daylight").is_err());
        assert_eq!(std::fs::read_to_string(d.join("notes.txt")).unwrap(), "keep");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn daylight_refuses_an_existing_scene_before_writing() {
        let d = std::env::temp_dir().join(format!("daylight-existing-{}", std::process::id()));
        std::fs::create_dir_all(d.join("scenes")).unwrap();
        let scene = d.join("scenes/main.scene.json");
        std::fs::write(&scene, "existing scene").unwrap();
        assert_eq!(create(&d, "daylight").unwrap_err().code, "exists");
        assert_eq!(std::fs::read_to_string(scene).unwrap(), "existing scene");
        assert!(!d.join("game.json").exists());
        assert!(!d.join("docs/README.md").exists());
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Every template creates a project the validator finds clean.
    #[test]
    fn every_template_is_valid() {
        for t in &ALL {
            let d = std::env::temp_dir().join(format!(
                "bhippi-template-{}-{}",
                t.key,
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            let files = create(&d, t.key).unwrap();
            assert!(files.iter().any(|f| f.starts_with("tests/")), "{} has a test", t.key);
            let report = bhippi_engine::files::validate_project(
                &d,
                &bhippi_engine::registry(),
                &bhippi_engine::files::Migrations::new(),
            );
            assert!(report.is_clean(), "{}: {:?}", t.key, report.errors);
            assert_eq!(create(&d, t.key).unwrap_err().code, "exists");
            std::fs::remove_dir_all(&d).ok();
        }
        assert_eq!(
            create(Path::new("."), "runer").unwrap_err().did_you_mean,
            vec!["runner".to_string()]
        );
    }
}
