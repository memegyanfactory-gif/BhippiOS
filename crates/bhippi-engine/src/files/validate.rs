//! The project validator (engine plan G2.3, §5.4): checks a whole game
//! project and reports every problem as an [`EngineError`] in the §6.2
//! format, sorted by place, so an agent can fix them one by one.
//!
//! - **Structure:** `game.json` at the root; only the agreed top-level
//!   folders and files; each project file in the folder for its kind.
//! - **Names:** lowercase and hyphenated (`level-1.scene.json`), with the
//!   corrected name in the fix.
//! - **Schemas:** every project file through [`super::check_file`].
//! - **References:** the start scene, material textures, UI images and
//!   button scripts exist (with did-you-mean on a near miss); UI ids are
//!   unique in their file.
//! - **Unused assets:** a file under `assets/` that no project file or
//!   script mentions.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{FileKind, Migrations, check_file};
use crate::world::{EngineError, Registry, did_you_mean};

/// Top-level entries a project may have.
const TOP_LEVEL: [&str; 17] = [
    "LICENSE",
    "LICENSE.md",
    "game.json",
    "plan.json",
    "PLAN.md",
    "README.md",
    "docs",
    "scenes",
    "prefabs",
    "world",
    "scripts",
    "ui",
    "materials",
    "graphs",
    "assets",
    "tests",
    ".bhippi",
];
/// What says that the folder is an app's as well (a phone app with the game
/// inside it): what else lies at its root is the app's, not the game's.
const APP_FILES: [&str; 9] = [
    "package.json",
    "pubspec.yaml",
    "settings.gradle",
    "settings.gradle.kts",
    "Cargo.toml",
    "capacitor.config.ts",
    "capacitor.config.js",
    "capacitor.config.json",
    "app.json",
];

/// Whether an entry at the root belongs to tools or an app beside the game,
/// so the game does not read it.
fn beside_the_game(name: &str, app: bool) -> bool {
    name == "node_modules" || (app && !TOP_LEVEL.contains(&name))
}

/// Faults that leave the game whole: an asset nothing uses, a file in an
/// unknown folder or with an untidy name. `game_validate` reports them, and
/// the game opens and plays all the same.
const UNTIDY: [&str; 4] = ["unused_asset", "unexpected_path", "wrong_folder", "bad_name"];

/// What the validator found.
#[derive(Debug, Default)]
pub struct Report {
    pub errors: Vec<EngineError>,
    /// Files looked at.
    pub files: usize,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        self.errors.is_empty()
    }

    /// What keeps the game from running, without what is only untidy.
    pub fn broken(&self) -> Vec<&EngineError> {
        self.errors.iter().filter(|e| !UNTIDY.contains(&&*e.code)).collect()
    }

    /// Names, folders and spare files: worth a look, in nobody's way.
    pub fn untidy(&self) -> Vec<&EngineError> {
        self.errors.iter().filter(|e| UNTIDY.contains(&&*e.code)).collect()
    }

    /// The first error that keeps the game from opening, and the names and
    /// folders to put right some time.
    pub fn opening(self) -> (Option<EngineError>, Vec<EngineError>) {
        let (untidy, broken): (Vec<_>, Vec<_>) =
            self.errors.into_iter().partition(|e| UNTIDY.contains(&&*e.code));
        let told = ["wrong_folder", "bad_name"];
        let untidy = untidy.into_iter().filter(|e| told.contains(&&*e.code)).collect();
        (broken.into_iter().next(), untidy)
    }

    /// The errors as the §6.2 JSON list: `{ "ok": …, "errors": [ … ] }`.
    pub fn to_json(&self) -> Value {
        serde_json::json!({ "ok": self.is_clean(), "files": self.files, "errors": self.errors })
    }
}

/// Every file of the project (relative paths with `/`), skipping `.bhippi/`.
pub fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    let app = APP_FILES.iter().any(|f| root.join(f).is_file());
    while let Some(rel) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(root.join(&rel)) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let child = rel.join(&name);
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            // Hidden entries (.git, .gitignore, .bhippi, editor settings)
            // belong to tools around the game, not to it.
            // GameBench exports a second copy of the game here. Only the
            // root output directory is reserved. Nested assets still count.
            if name.starts_with('.') || (is_dir && rel.as_os_str().is_empty() && name == "export") {
                continue;
            }
            if rel.as_os_str().is_empty() && beside_the_game(&name, app) {
                continue;
            }
            if is_dir {
                stack.push(child);
            } else {
                out.push(child.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// When each file a running game reads was last changed, and its length.
pub type Stamps = std::collections::BTreeMap<String, (std::time::SystemTime, u64)>;

/// The stamp of one file of the project, if it is there.
pub fn stamp(root: &Path, file: &str) -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(root.join(file)).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// The stamps of everything the game reads: not its plan, docs and tests.
pub fn stamps(root: &Path) -> Stamps {
    let folders =
        ["scenes/", "prefabs/", "world/", "scripts/", "ui/", "assets/", "materials/", "graphs/"];
    walk(root)
        .into_iter()
        .filter(|f| f == "game.json" || folders.iter().any(|d| f.starts_with(d)))
        .filter_map(|f| stamp(root, &f).map(|s| (f, s)))
        .collect()
}

/// Files in folders of the maker's own that the game names, so an export has
/// to take them along.
pub fn named_elsewhere(root: &Path) -> Vec<String> {
    let files = walk(root);
    let own = |f: &str| TOP_LEVEL.contains(&f.split('/').next().unwrap_or(f));
    let game = ["scenes/", "prefabs/", "scripts/", "ui/", "materials/"];
    let text: String = files
        .iter()
        .filter(|f| *f == "game.json" || game.iter().any(|d| f.starts_with(d)))
        .filter_map(|f| std::fs::read_to_string(root.join(f)).ok())
        .collect::<Vec<_>>()
        .join("\n");
    files.into_iter().filter(|f| f.contains('/') && !own(f) && text.contains(f.as_str())).collect()
}

/// The name part to check (without the folder and the kind's suffix).
fn stem_of(path: &str) -> (&str, &str) {
    let file = path.rsplit('/').next().unwrap_or(path);
    for suffix in [
        ".scene.json",
        ".prefab.json",
        ".ui.json",
        ".mat.json",
        ".graph.json",
        ".test.ts",
        ".d.ts",
        ".model.txt",
        ".paint.txt",
        ".vehicle.json",
    ] {
        if let Some(stem) = file.strip_suffix(suffix) {
            return (stem, suffix);
        }
    }
    match file.rsplit_once('.') {
        Some((stem, _)) => (stem, &file[stem.len()..]),
        None => (file, ""),
    }
}

/// Words for people beside the assets: licences, credits, read-me files.
/// They keep the name they came with, and no scene has to use them. Lists a
/// model or picture is made from (`.model.txt`) are not among them.
fn is_document(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let made = [".model.txt", ".paint.txt", ".base.txt", ".draw.txt"];
    let (stem, ending) = file.rsplit_once('.').unwrap_or((file.as_str(), ""));
    let known = ["license", "licence", "readme", "notice", "copying", "credits"];
    (matches!(ending, "md" | "txt") && !made.iter().any(|m| file.ends_with(m)))
        || (ending.is_empty() && known.iter().any(|k| stem.starts_with(k)))
}

fn is_font(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".ttf") || path.ends_with(".otf")
}

/// Lowercase letters and digits in hyphen-separated words.
fn good_name(stem: &str) -> bool {
    !stem.is_empty()
        && stem.split('-').all(|w| {
            !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// `Big Coin_2` → `big-coin-2`.
fn fixed_name(stem: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in stem.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            out.push('-');
        }
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        } else {
            out.push('-');
            prev_lower = false;
        }
    }
    let parts: Vec<&str> = out.split('-').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() { "unnamed".into() } else { parts.join("-") }
}

/// The folder each project file kind belongs in.
fn folder_for(kind: FileKind) -> Option<&'static str> {
    match kind {
        FileKind::Game | FileKind::Plan => None,
        FileKind::Scene => Some("scenes"),
        FileKind::Prefab => Some("prefabs"),
        FileKind::Ui => Some("ui"),
        FileKind::Material => Some("materials"),
    }
}

/// Checks the project at `root`.
pub fn validate_project(root: &Path, registry: &Registry, migrations: &Migrations) -> Report {
    let files = walk(root);
    let mut errors = Vec::new();
    let all: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let near = |path: &str| did_you_mean(path, all.iter().copied());

    if !all.contains("game.json") {
        errors.push(
            EngineError::new(
                "no_game_file",
                "game.json",
                "The project has no game.json at its root.",
            )
            .fix("Create game.json (game_new makes one from a template)."),
        );
    }
    // Structure and names.
    let mut reported_top = BTreeSet::new();
    for path in &files {
        let top = path.split('/').next().unwrap_or(path);
        if !TOP_LEVEL.contains(&top) {
            if reported_top.insert(top.to_string()) {
                errors.push(
                    EngineError::new(
                        "unexpected_path",
                        top,
                        format!("'{top}' is not part of the project layout."),
                    )
                    .suggest(did_you_mean(top, TOP_LEVEL))
                    .fix("It may stay: the game does not need it moved."),
                );
            }
            continue;
        }
        let document = is_document(path);
        if top == "assets" && !document {
            // Any folder will do; loose files are hard to find again.
            if path.matches('/').count() < 2 {
                errors.push(
                    EngineError::new("wrong_folder", path.as_str(), "This lies loose in assets/.")
                        .fix("A folder such as assets/models/ or assets/audio/ keeps it tidy."),
                );
            }
        }
        if let Some(kind) = FileKind::of(path) {
            let expected = folder_for(kind);
            let wrong = match expected {
                Some(folder) => !path.starts_with(&format!("{folder}/")),
                None => path.contains('/'),
            };
            if wrong {
                let file = path.rsplit('/').next().unwrap_or(path);
                let target = expected.map_or(file.to_string(), |f| format!("{f}/{file}"));
                errors.push(
                    EngineError::new(
                        "wrong_folder",
                        path.as_str(),
                        format!(
                            "A {} file belongs in {}.",
                            kind.name(),
                            expected.map_or("the project root".into(), |f| format!("{f}/"))
                        ),
                    )
                    .fix(format!("Move it to {target}.")),
                );
            }
        } else if path.ends_with(".json") && ["scenes", "prefabs", "ui", "materials"].contains(&top)
        {
            errors.push(
                EngineError::new("bad_name", path.as_str(), "This JSON file has no kind suffix.")
                    .fix("Name it *.scene.json, *.prefab.json, *.ui.json or *.mat.json for its folder."),
            );
        }
        let is_graph = path.to_ascii_lowercase().ends_with(bhippi_graph::file::SUFFIX);
        if is_graph != (top == "graphs") {
            errors.push(
                EngineError::new(
                    "wrong_folder",
                    path.as_str(),
                    "graphs/ holds the project's *.graph.json files, and only those.",
                )
                .fix("Move the file, or name a graph graphs/<name>.graph.json."),
            );
        }
        if path.ends_with(".ts") && !["scripts", "tests", "docs"].contains(&top) {
            errors.push(
                EngineError::new(
                    "wrong_folder",
                    path.as_str(),
                    "Scripts belong in scripts/ (tests in tests/).",
                )
                .fix(format!("Move it to scripts/{}.", path.rsplit('/').next().unwrap_or(path))),
            );
        }
        let is_named_file =
            !matches!(path.as_str(), "game.json" | "plan.json" | "PLAN.md" | "README.md");
        let (stem, suffix) = stem_of(path);
        if is_named_file && !document && top != "docs" && !good_name(stem) {
            let folder = path.rsplit_once('/').map_or("", |(f, _)| f);
            let better = format!(
                "{}{}{suffix}",
                if folder.is_empty() { String::new() } else { format!("{folder}/") },
                fixed_name(stem)
            );
            errors.push(
                EngineError::new(
                    "bad_name",
                    path.as_str(),
                    format!("'{stem}' is not lowercase and hyphenated."),
                )
                .fix(format!("Rename it to {better}.")),
            );
        }
    }
    // Schemas and references.
    let mut mentioned = String::new();
    let mut rigs = crate::anim::Rigs::new(root);
    for path in &files {
        if ![".json", ".ts", ".js", ".md"].iter().any(|x| path.ends_with(x)) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(path)) else { continue };
        mentioned.push_str(&text);
        mentioned.push('\n');
        // What lies in a folder of the maker's own is not the game's.
        if !TOP_LEVEL.contains(&path.split('/').next().unwrap_or(path)) {
            continue;
        }
        // Node graphs have their own reader (types, loops, unknown names).
        if bhippi_graph::file::is_graph_file(Path::new(path)) {
            if let Err(e) = bhippi_graph::Graph::from_json(&text) {
                errors.push(
                    EngineError::new(e.code, format!("{path}: {}", e.location), e.message)
                        .suggest(e.did_you_mean)
                        .fix(e.fix),
                );
            }
            continue;
        }
        let Some(kind) = FileKind::of(path) else { continue };
        let value = match check_file(path, &text, registry, migrations) {
            Ok(checked) => checked.value,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        // (pointer, path, what) of each file this one refers to.
        let mut refs: Vec<(String, String, &str)> = Vec::new();
        let mut refer = |pointer: &str, target: &str, what: &'static str| {
            refs.push((pointer.to_string(), target.to_string(), what));
        };
        match kind {
            FileKind::Game => {
                if let Some(s) = value["start_scene"].as_str() {
                    refer("/start_scene", s, "start scene");
                }
            }
            FileKind::Material => {
                for key in ["base_color_texture", "normal_texture"] {
                    if let Some(t) = value[key].as_str() {
                        refer(&format!("/{key}"), t, "texture");
                    }
                }
            }
            FileKind::Ui => {
                let mut ids = BTreeSet::new();
                let mut stack = vec![(value["root"].clone(), "/root".to_string())];
                while let Some((node, pointer)) = stack.pop() {
                    if let Some(id) = node["id"].as_str()
                        && !ids.insert(id.to_string())
                    {
                        errors.push(
                            EngineError::new(
                                "duplicate_id",
                                format!("{path}:{pointer}/id"),
                                format!("Two widgets use the id '{id}'."),
                            )
                            .fix("Give each widget its own id."),
                        );
                    }
                    if let Some(img) = node["image"].as_str() {
                        refer(&format!("{pointer}/image"), img, "image");
                    }
                    if let Some(font) = node["font"].as_str() {
                        // A family's folder stands for the files in it.
                        let folder = format!("{}/", font.trim_end_matches('/'));
                        let first = files.iter().find(|f| f.starts_with(&folder) && is_font(f));
                        refer(&format!("{pointer}/font"), first.map_or(font, |f| f), "font");
                    }
                    if let Some(click) = node["on_click"].as_str() {
                        refer(&format!("{pointer}/on_click"), click, "script");
                    }
                    if let Some(kids) = node["children"].as_array() {
                        for (i, k) in kids.iter().enumerate() {
                            stack.push((k.clone(), format!("{pointer}/children/{i}")));
                        }
                    }
                }
            }
            FileKind::Scene => {
                let read = super::prefab::from_project(root);
                match super::prefab::load(&text, registry, path, &read) {
                    Ok(world) => {
                        errors.extend(crate::anim::check(&world, &mut rigs, path));
                        let (wrong, pictures) = crate::looks::check(&world, root, path);
                        errors.extend(wrong);
                        mentioned.extend(pictures.into_iter().map(|p| p + "\n"));
                    }
                    Err(e) => errors.push(e),
                }
            }
            FileKind::Prefab | FileKind::Plan => {}
        }
        for (pointer, target, what) in refs {
            let clean = target.split('#').next().unwrap_or(&target);
            if !all.contains(clean) {
                errors.push(
                    EngineError::new(
                        "missing_file",
                        format!("{path}:{pointer}"),
                        format!("The {what} '{clean}' does not exist."),
                    )
                    .suggest(near(clean))
                    .fix("Fix the path (relative to the project root), or add the file."),
                );
            }
        }
    }
    // Unused assets.
    for path in files.iter().filter(|p| p.starts_with("assets/")) {
        // The lists or the Blender file a model is made from (G3.14, G3.26) go with the model.
        let made = [
            ".model.txt",
            ".paint.txt",
            ".base.txt",
            ".blend",
            ".vehicle.json",
            ".building.json",
            ".plant.json",
        ]
        .iter()
        .find_map(|s| path.strip_suffix(s));
        if made.is_some_and(|stem| all.contains(format!("{stem}.glb").as_str())) {
            continue;
        }
        // A font is used by its file or by the folder of its family.
        let family = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let by_folder = is_font(path)
            && family.matches('/').count() > 1
            && mentioned.contains(&format!("\"{family}"));
        // So are the models of a world: its scene names their folder alone.
        let piece = path.ends_with(".glb")
            && mentioned.contains("\"landscape\"")
            && (family == "assets/pieces" || mentioned.contains(&format!("\"{family}\"")));
        if !mentioned.contains(path.as_str()) && !is_document(path) && !by_folder && !piece {
            errors.push(
                EngineError::new(
                    "unused_asset",
                    path.as_str(),
                    "No project file or script uses this asset.",
                )
                .fix("Reference it from a scene, material, UI or script, or delete it."),
            );
        }
    }
    errors.sort_by(|a, b| a.location.cmp(&b.location).then_with(|| a.code.cmp(&b.code)));
    Report { errors, files: files.len() }
}
