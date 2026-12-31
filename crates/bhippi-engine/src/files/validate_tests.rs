use std::path::{Path, PathBuf};

use super::validate::{Report, validate_project};
use super::{FileKind, Migrations};
use crate::world::Registry;

/// A small valid project in a fresh temp folder.
fn project(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("bhippi-validate-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let files: [(&str, &str); 6] = [
        (
            "game.json",
            r#"{ "version": 1, "name": "Coin Run", "dimension": "3d", "start_scene": "scenes/level-1.scene.json",
                 "targets": ["windows"], "engine": "0.1.21" }"#,
        ),
        (
            "scenes/level-1.scene.json",
            r#"{ "version": 1, "entities": [ { "id": 1, "name": "Level 1",
                 "components": { "transform": { "translation": [0, 0, 0] } } } ] }"#,
        ),
        (
            "materials/gold.mat.json",
            r#"{ "version": 1, "base_color_texture": "assets/textures/gold.png", "metallic": 1.0 }"#,
        ),
        (
            "ui/hud.ui.json",
            r#"{ "version": 1, "root": { "id": "hud", "kind": "panel", "children": [
                 { "id": "pause", "kind": "button", "image": "assets/sprites/pause.png", "on_click": "scripts/hud.ts#pause" } ] } }"#,
        ),
        ("scripts/hud.ts", "export function pause() {}\n"),
        ("docs/hud.md", "# HUD\n"),
    ];
    for (path, text) in files {
        write(&root, path, text);
    }
    write(&root, "assets/textures/gold.png", "png");
    write(&root, "assets/sprites/pause.png", "png");
    root
}

fn write(root: &Path, path: &str, text: &str) {
    let p = root.join(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn check(root: &Path) -> Report {
    validate_project(root, &Registry::new(), &Migrations::new())
}

fn codes(r: &Report) -> Vec<(String, String)> {
    r.errors.iter().map(|e| (e.code.clone(), e.location.clone())).collect()
}

#[test]
fn exported_game_does_not_reenter_source_validation() {
    let root = project("export");
    write(&root, "export/demo/game.json", "second game's manifest");
    write(&root, "export/demo/demo.exe", "binary");
    let report = check(&root);
    assert!(report.is_clean(), "{:?}", report.errors);
    assert_eq!(report.files, 8);
    write(&root, "assets/export/extra.png", "png");
    assert_eq!(check(&root).files, 9);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_tidy_project_is_clean() {
    let root = project("clean");
    let r = check(&root);
    assert!(r.is_clean(), "{:#?}", r.errors);
    assert_eq!(r.files, 8);
    std::fs::remove_dir_all(root).ok();
}

/// B5: each kind of mistake gives exactly one error in the §6.2 format.
#[test]
fn each_mistake_gives_one_actionable_error() {
    // A misspelled component.
    let root = project("component");
    write(
        &root,
        "scenes/level-1.scene.json",
        r#"{ "version": 1, "entities": [ { "id": 1, "components": { "transfrom": {} } } ] }"#,
    );
    let r = check(&root);
    assert_eq!(r.errors.len(), 1, "{:#?}", r.errors);
    assert_eq!(r.errors[0].code, "unknown_component");
    assert_eq!(r.errors[0].did_you_mean, vec!["transform"]);
    std::fs::remove_dir_all(&root).ok();

    // A dangling reference, with the near file suggested.
    let root = project("reference");
    write(
        &root,
        "materials/gold.mat.json",
        r#"{ "version": 1, "base_color_texture": "assets/textures/gld.png" }"#,
    );
    let r = check(&root);
    let missing: Vec<_> = r.errors.iter().filter(|e| e.code == "missing_file").collect();
    assert_eq!(missing.len(), 1, "{:#?}", r.errors);
    assert_eq!(missing[0].location, "materials/gold.mat.json:/base_color_texture");
    assert_eq!(missing[0].did_you_mean, vec!["assets/textures/gold.png"]);
    // gold.png is now unused: that is its own, separate error.
    assert_eq!(codes(&r).len(), 2, "{:#?}", r.errors);
    std::fs::remove_dir_all(&root).ok();

    // A file in the wrong folder.
    let root = project("folder");
    std::fs::rename(root.join("materials/gold.mat.json"), root.join("scenes/gold.mat.json"))
        .unwrap();
    let r = check(&root);
    assert_eq!(
        codes(&r),
        vec![("wrong_folder".into(), "scenes/gold.mat.json".into())],
        "{:#?}",
        r.errors
    );
    assert_eq!(r.errors[0].fix, "Move it to materials/gold.mat.json.");
    std::fs::remove_dir_all(&root).ok();

    // A wrong file name, with the fixed name.
    let root = project("name");
    std::fs::rename(root.join("scripts/hud.ts"), root.join("scripts/Hud_Main.ts")).unwrap();
    write(
        &root,
        "ui/hud.ui.json",
        r#"{ "version": 1, "root": { "id": "hud", "kind": "panel", "children": [
         { "id": "pause", "kind": "button", "image": "assets/sprites/pause.png", "on_click": "scripts/Hud_Main.ts#pause" } ] } }"#,
    );
    let r = check(&root);
    assert_eq!(
        codes(&r),
        vec![("bad_name".into(), "scripts/Hud_Main.ts".into())],
        "{:#?}",
        r.errors
    );
    assert_eq!(r.errors[0].fix, "Rename it to scripts/hud-main.ts.");
    std::fs::remove_dir_all(&root).ok();

    // An unused asset.
    let root = project("unused");
    write(&root, "assets/audio/coin.ogg", "ogg");
    let r = check(&root);
    assert_eq!(
        codes(&r),
        vec![("unused_asset".into(), "assets/audio/coin.ogg".into())],
        "{:#?}",
        r.errors
    );
    std::fs::remove_dir_all(&root).ok();
}

/// The models of a world are used by the folder that its scene names.
#[test]
fn the_models_of_a_world_are_in_use() {
    let root = project("pieces");
    write(&root, "assets/pieces/oak.glb", "a model");
    write(&root, "world/town.json", r#"{"size":[100,100],"ground":{"step":50}}"#);
    let unused = || {
        let r = validate_project(&root, &crate::registry(), &Migrations::new());
        r.errors.iter().filter(|e| e.code == "unused_asset").count()
    };
    assert_eq!(unused(), 1, "no scene has a world");
    let scene = r#"{ "version": 1, "entities": [ { "id": 1, "name": "World",
         "components": { "landscape": { "file": "world/town.json" } } } ] }"#;
    write(&root, "scenes/level-1.scene.json", scene);
    assert_eq!(unused(), 0);
    std::fs::remove_dir_all(&root).ok();
}

/// Materials of the library on things: what is wrong with one is told, and
/// the pictures that one is painted from are missed, or in use.
#[test]
fn looks_are_checked_with_their_pictures() {
    let library = bhippi_material::Library::built_in();
    let painted = library.materials.values().find(|m| !library.photographs(m).is_empty()).unwrap();
    let root = project("looks");
    let scene = |looks: &str| {
        let text = format!(
            r#"{{ "version": 1, "entities": [{{ "id": 1, "name": "ball", "components": {{
             "mesh": {{ "primitive": "sphere" }}, "looks": {{ "parts": [{looks}] }} }} }}] }}"#
        );
        write(&root, "scenes/ball.scene.json", &text);
        validate_project(&root, &crate::registry(), &Migrations::new()).errors
    };
    let errors =
        scene(r#"{ "look": "steel-brush" }, { "look": "steel-brushed", "set": { "no.word": 1 } }"#);
    let told: Vec<_> = errors.iter().map(|e| (e.code.as_str(), e.location.as_str())).collect();
    let at = |i: usize| format!("scenes/ball.scene.json: ball/looks/parts/{i}");
    assert_eq!(told, [("bad_look", at(0).as_str()), ("bad_look", at(1).as_str())], "{errors:#?}");
    assert!(errors[0].message.contains("steel-brushed"), "{}", errors[0].message);
    let photo = format!(r#"{{ "look": "{}" }}"#, painted.id);
    let errors = scene(&photo);
    assert!(errors.len() >= 3 && errors.iter().all(|e| e.code == "missing_file"), "{errors:#?}");
    for at in library.photographs(painted).into_iter().flat_map(crate::looks::pictures_of) {
        write(&root, &at, "a picture");
    }
    assert_eq!(scene(&photo), []);
    let unused = scene(r#"{ "look": "steel-brushed" }"#);
    assert!(unused.len() >= 3 && unused.iter().all(|e| e.code == "unused_asset"), "{unused:#?}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn layout_rules() {
    let root = project("layout");
    std::fs::remove_file(root.join("game.json")).unwrap();
    write(&root, "stuff/notes.txt", "x");
    write(&root, "assets/pictures/a.png", "x");
    write(&root, "assets/loose.png", "x");
    write(
        &root,
        "ui/menu.ui.json",
        r#"{ "version": 1, "root": { "id": "a", "kind": "panel", "children": [ { "id": "a", "kind": "text" } ] } }"#,
    );
    let r = check(&root);
    let got: Vec<&str> = r.errors.iter().map(|e| e.code.as_str()).collect();
    for want in ["no_game_file", "unexpected_path", "wrong_folder", "duplicate_id", "unused_asset"]
    {
        assert!(got.contains(&want), "{want} missing in {:#?}", r.errors);
    }
    let json = r.to_json();
    assert_eq!(json["ok"], false);
    assert!(json["errors"][0]["where"].is_string());
    let _ = FileKind::Game;
    std::fs::remove_dir_all(root).ok();
}

/// Games live in git repositories: .git and other hidden entries are not part of the layout.
#[test]
fn hidden_entries_are_ignored() {
    let root = std::env::temp_dir().join(format!("bhippi-validate-hidden-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".git/objects")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main").unwrap();
    std::fs::write(root.join(".gitignore"), "target/").unwrap();
    std::fs::write(root.join("LICENSE"), "MIT").unwrap();
    let paths: Vec<String> = super::validate::walk(&root);
    assert!(paths.iter().all(|p| !p.starts_with('.')), "{paths:?}");
    assert!(paths.contains(&"LICENSE".to_string()));
    std::fs::remove_dir_all(root).ok();
}

/// An app with the game in the same folder: packages and the app's own files
/// are not the game's, so they are no fault.
#[test]
fn an_app_around_the_game_is_left_alone() {
    let root = project("app");
    write(&root, "node_modules/x/index.js", "x");
    assert!(check(&root).is_clean(), "{:#?}", check(&root).errors);
    write(&root, "src/App.tsx", "x");
    assert_eq!(codes(&check(&root)), vec![("unexpected_path".into(), "src".into())]);
    write(&root, "package.json", "{}");
    let r = check(&root);
    assert!(r.is_clean(), "{:#?}", r.errors);
    std::fs::remove_dir_all(root).ok();
}

/// Node graphs (G3.31): in `graphs/`, checked with the node types' own names.
#[test]
fn graphs_are_checked_in_their_folder() {
    let root = project("graphs");
    let good = bhippi_graph::recipes::ground().to_json();
    write(&root, "graphs/ground.graph.json", &good);
    let r = check(&root);
    assert!(r.is_clean(), "{:#?}", r.errors);
    write(&root, "graphs/bad.graph.json", &good.replacen("\"displace\"", "\"displase\"", 1));
    write(&root, "scripts/lost.graph.json", &good);
    let r = check(&root);
    let e = r.errors.iter().find(|e| e.code == "unknown_node_type").expect("the bad graph");
    assert!(e.location.starts_with("graphs/bad.graph.json"), "{e}");
    assert_eq!(e.did_you_mean, ["displace"]);
    assert!(r.errors.iter().any(|e| e.code == "wrong_folder" && e.location.contains("lost")));
    std::fs::remove_dir_all(root).ok();
}

/// Licences and read-me files keep their names; an untidy name of anything
/// else is reported and does not keep the game from opening.
#[test]
fn documents_keep_their_names_and_untidy_ones_do_not_stop_a_game() {
    let root = project("documents");
    write(&root, "assets/hdri/LICENSES.md", "CC0");
    write(&root, "assets/textures/LICENSE", "MIT");
    write(&root, "assets/audio/Read Me.txt", "thanks");
    let r = check(&root);
    assert!(r.is_clean(), "{:#?}", r.errors);
    write(&root, "assets/hdri/Studio_09.bhdr", "x");
    write(&root, "assets/models/Old.model.txt", "x");
    let r = check(&root);
    let bad: Vec<_> = r.errors.iter().filter(|e| e.code == "bad_name").collect();
    assert_eq!(bad.len(), 2, "{:#?}", r.errors);
    let (broken, untidy) = r.opening();
    assert!(broken.is_none(), "{broken:?}");
    assert_eq!(untidy.len(), 2, "two names; any folder will do: {untidy:#?}");
    // A scene that is not there still does.
    std::fs::remove_file(root.join("scenes/level-1.scene.json")).unwrap();
    assert_eq!(check(&root).opening().0.unwrap().code, "missing_file");
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_hud_font_is_a_file_or_the_folder_of_its_family() {
    let root = project("fonts");
    write(&root, "assets/fonts/fast-lane/fast-lane-wght.ttf", "font");
    write(&root, "assets/fonts/fast-lane/ofl.txt", "licence");
    let hud = |font: &str| {
        let text = format!(
            r#"{{ "version": 1, "root": {{ "id": "hud", "kind": "panel", "children": [
                 {{ "id": "speed", "kind": "text", "text": "120", "font": "{font}", "font_weight": 700 }},
                 {{ "id": "pause", "kind": "button", "image": "assets/sprites/pause.png" }} ] }} }}"#
        );
        write(&root, "ui/hud.ui.json", &text);
        check(&root).errors
    };
    assert_eq!(hud("assets/fonts/fast-lane"), []);
    assert_eq!(hud("assets/fonts/fast-lane/fast-lane-wght.ttf"), []);
    let wrong = hud("assets/fonts/fast-line");
    assert!(
        wrong.iter().any(|e| e.code == "missing_file" && e.message.contains("font")),
        "{wrong:?}"
    );
}
