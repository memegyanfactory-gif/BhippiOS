//! What a game is made of, in order (the Game pane's Content panel): every
//! project file under the category it belongs to, with the files a model is
//! made from counted as part of the model, and small pictures of those that
//! can be shown.

use std::path::Path;
use std::time::SystemTime;

use bhippi_engine::files::{project_files, stamp};

pub use crate::pictures::{Pictures, has_picture, kept_picture, kept_wave};

/// What a thing is, in the order the kinds are listed: the filter tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Level,
    Prefab,
    Model,
    Terrain,
    Material,
    Shader,
    Texture,
    Sprite,
    Effect,
    Hud,
    Video,
    Sound,
    Script,
    Graph,
    Font,
    Light,
    Test,
    Document,
    Data,
}

impl Kind {
    pub const ALL: [Self; 19] = [
        Self::Level,
        Self::Prefab,
        Self::Model,
        Self::Terrain,
        Self::Material,
        Self::Shader,
        Self::Texture,
        Self::Sprite,
        Self::Effect,
        Self::Hud,
        Self::Video,
        Self::Sound,
        Self::Script,
        Self::Graph,
        Self::Font,
        Self::Light,
        Self::Test,
        Self::Document,
        Self::Data,
    ];

    /// The tag's words.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Level => "Levels",
            Self::Prefab => "Prefabs",
            Self::Model => "Models",
            Self::Terrain => "Terrain",
            Self::Material => "Materials",
            Self::Shader => "Shaders",
            Self::Texture => "Textures",
            Self::Sprite => "Sprites",
            Self::Effect => "FX",
            Self::Hud => "HUD",
            Self::Video => "Video",
            Self::Sound => "Sounds",
            Self::Script => "Scripts",
            Self::Graph => "Node graphs",
            Self::Font => "Fonts",
            Self::Light => "Lighting",
            Self::Test => "Tests",
            Self::Document => "Documents",
            Self::Data => "Data",
        }
    }

    /// One of them, under its name.
    pub fn one(self) -> &'static str {
        match self {
            Self::Level => "Level",
            Self::Prefab => "Prefab",
            Self::Model => "Model",
            Self::Terrain => "Terrain",
            Self::Material => "Material",
            Self::Shader => "Shader",
            Self::Texture => "Texture",
            Self::Sprite => "Sprite",
            Self::Effect => "Effect",
            Self::Hud => "HUD",
            Self::Video => "Video",
            Self::Sound => "Sound",
            Self::Script => "Script",
            Self::Graph => "Node graph",
            Self::Font => "Font",
            Self::Light => "Baked light",
            Self::Test => "Test",
            Self::Document => "Document",
            Self::Data => "Data",
        }
    }

    /// What a project file is, by where it lies and how it ends.
    fn of(path: &str) -> Self {
        let ending = path.rsplit('.').next().unwrap_or_default().to_lowercase();
        match ending.as_str() {
            "mp4" | "webm" | "mov" | "mkv" | "ogv" => return Self::Video,
            "wgsl" | "glsl" | "hlsl" | "vert" | "frag" => return Self::Shader,
            _ => {}
        }
        const FOLDERS: [(&str, Kind); 14] = [
            ("scenes/", Kind::Level),
            ("prefabs/", Kind::Prefab),
            ("assets/models/", Kind::Model),
            ("materials/", Kind::Material),
            ("assets/textures/", Kind::Texture),
            ("assets/sprites/", Kind::Sprite),
            ("assets/tiles/", Kind::Sprite),
            ("assets/audio/", Kind::Sound),
            ("ui/", Kind::Hud),
            ("scripts/", Kind::Script),
            ("graphs/", Kind::Graph),
            ("assets/fonts/", Kind::Font),
            ("assets/light/", Kind::Light),
            ("tests/", Kind::Test),
        ];
        let place = FOLDERS.iter().find(|(f, _)| path.starts_with(f)).map(|(_, k)| *k);
        place.unwrap_or(if path.starts_with("docs/") || ending == "md" {
            Self::Document
        } else {
            Self::Data
        })
    }
}

/// The other tags a thing has: land and fire are found by their names, and
/// what a prefab or a graph makes by what is in it.
fn also(root: &Path, path: &str, name: &str, kind: Kind) -> Vec<Kind> {
    const LAND: [&str; 12] = [
        "terrain",
        "land",
        "landscape",
        "ground",
        "cliff",
        "hill",
        "hills",
        "mountain",
        "mountains",
        "island",
        "heightmap",
        "shore",
    ];
    const FX: [&str; 14] = [
        "fx",
        "vfx",
        "effect",
        "fire",
        "flame",
        "flames",
        "smoke",
        "spark",
        "sparks",
        "splash",
        "explosion",
        "fireflies",
        "embers",
        "dust",
    ];
    let seen = matches!(
        kind,
        Kind::Model | Kind::Texture | Kind::Material | Kind::Prefab | Kind::Graph | Kind::Sprite
    );
    if !seen {
        return Vec::new();
    }
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let (mut land, mut fx, mut shader) = (has(&LAND), has(&FX), false);
    if matches!(kind, Kind::Prefab | Kind::Graph)
        && let Ok(text) = std::fs::read_to_string(root.join(path))
    {
        fx |= text.contains("\"emitter\"");
        if kind == Kind::Graph {
            land |= text.contains("\"terrain\"");
            shader = text.contains("\"material\"") || text.contains("\"layer\"");
        }
    }
    [(land, Kind::Terrain), (fx, Kind::Effect), (shader, Kind::Shader)]
        .into_iter()
        .filter(|(is, _)| *is)
        .map(|(_, k)| k)
        .collect()
}

/// One thing in the list: a file, or a model with what it is made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Relative to the project, with `/`: the file that stands for it.
    pub path: String,
    /// Without the folder and the kind's ending.
    pub name: String,
    pub kind: Kind,
    /// Its other tags.
    pub also: Vec<Kind>,
    /// The folder it lies in, with `/` ("" at the root).
    pub folder: String,
    /// The lists it is made from, so Model mode can edit it.
    pub editable: bool,
    /// All its files.
    pub files: usize,
    pub bytes: u64,
    pub changed: Option<SystemTime>,
}

impl Item {
    pub fn is(&self, kind: Kind) -> bool {
        self.kind == kind || self.also.contains(&kind)
    }
}

/// The endings that are not part of a name.
pub(crate) const ENDINGS: [&str; 10] = [
    ".scene.json",
    ".prefab.json",
    ".ui.json",
    ".material.json",
    ".mat.json",
    ".graph.json",
    ".test.ts",
    ".d.ts",
    ".glb",
    ".ts",
];
/// The files a model is made from, beside it.
pub(crate) const MADE_FROM: [&str; 4] = [".model.txt", ".paint.txt", ".base.txt", ".blend"];

fn name_of(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    ENDINGS.iter().chain(&MADE_FROM).find_map(|e| file.strip_suffix(e)).unwrap_or(file)
}

/// Everything in the project, by kind and then by name.
pub fn list(root: &Path) -> Vec<Item> {
    let files = project_files(root);
    let all: std::collections::HashSet<&str> = files.iter().map(String::as_str).collect();
    let mut items: Vec<Item> = Vec::new();
    for path in &files {
        let kind = Kind::of(path);
        let stem = MADE_FROM.iter().find_map(|e| path.strip_suffix(e));
        if let Some(stem) = stem.filter(|_| kind == Kind::Model) {
            // Part of its model; a model not made yet stands for itself, once.
            let first = MADE_FROM.iter().map(|e| format!("{stem}{e}")).find(|p| all.contains(&**p));
            if all.contains(format!("{stem}.glb").as_str()) || first.as_ref() != Some(path) {
                continue;
            }
        }
        let beside = path.strip_suffix(".glb").or(stem).filter(|_| kind == Kind::Model);
        let parts: Vec<String> = beside
            .map(|s| MADE_FROM.iter().map(|e| format!("{s}{e}")).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p != path && all.contains(p.as_str()))
            .collect();
        let stamps: Vec<_> =
            std::iter::once(path).chain(&parts).filter_map(|p| stamp(root, p)).collect();
        let name = name_of(path).to_string();
        items.push(Item {
            also: also(root, path, &name, kind),
            name,
            kind,
            folder: path.rsplit_once('/').map_or(String::new(), |(f, _)| f.to_string()),
            editable: beside.is_some_and(|s| all.contains(format!("{s}.model.txt").as_str())),
            files: 1 + parts.len(),
            bytes: stamps.iter().map(|s| s.1).sum(),
            changed: stamps.iter().map(|s| s.0).max(),
            path: path.clone(),
        });
    }
    items.sort_by_cached_key(|i| (i.kind, i.name.to_lowercase(), i.path.clone()));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_grouped_and_a_model_is_one_thing() {
        let d = std::env::temp_dir().join(format!("bhippi-content-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for f in [
            "game.json",
            "package.json",
            "src/App.tsx",
            "node_modules/x/index.js",
            "scenes/main.scene.json",
            "assets/models/barrel.glb",
            "assets/models/barrel.model.txt",
            "assets/models/barrel.paint.txt",
            "assets/models/props/crate.model.txt",
            "assets/models/props/crate.paint.txt",
            "assets/models/rock.glb",
            "assets/textures/ground/grass.png",
            "assets/tiles/tiles.png",
            "scripts/player.ts",
            "tests/move.test.ts",
            "docs/readme.md",
        ] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "12345").unwrap();
        }
        std::fs::create_dir_all(d.join("prefabs")).unwrap();
        std::fs::write(d.join("prefabs/torch.prefab.json"), r#"{"c":{"emitter":{}}}"#).unwrap();
        std::fs::write(d.join("assets/models/near-land.glb"), "x").unwrap();
        std::fs::write(d.join("assets/textures/intro.mp4"), "x").unwrap();
        let items = list(&d);
        let of = |k: Kind| -> Vec<(&str, &str, usize, bool)> {
            items
                .iter()
                .filter(|i| i.is(k))
                .map(|i| (&*i.path, &*i.name, i.files, i.editable))
                .collect()
        };
        assert_eq!(
            of(Kind::Model),
            vec![
                ("assets/models/barrel.glb", "barrel", 3, true),
                ("assets/models/props/crate.model.txt", "crate", 2, true),
                ("assets/models/near-land.glb", "near-land", 1, false),
                ("assets/models/rock.glb", "rock", 1, false),
            ]
        );
        let barrel = items.iter().find(|i| i.name == "barrel").unwrap();
        assert_eq!((barrel.bytes, &*barrel.folder), (15, "assets/models"));
        assert_eq!(of(Kind::Level), vec![("scenes/main.scene.json", "main", 1, false)]);
        assert_eq!(of(Kind::Texture).len(), 1);
        assert_eq!(of(Kind::Video)[0].1, "intro.mp4");
        assert_eq!(of(Kind::Terrain)[0].1, "near-land");
        assert_eq!(of(Kind::Effect)[0].1, "torch");
        assert_eq!(of(Kind::Sprite).len(), 1);
        assert_eq!(of(Kind::Test)[0].1, "move");
        // The app around the game is not the game's content.
        assert_eq!(of(Kind::Data), vec![("game.json", "game.json", 1, false)]);
        assert_eq!(items.len(), 13);
        let _ = std::fs::remove_dir_all(&d);
    }
}
