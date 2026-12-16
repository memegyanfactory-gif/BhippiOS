use super::*;

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("bhippi-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn said(o: &ToolOutput) -> Value {
    serde_json::from_str(o.content[0]["text"].as_str().unwrap()).unwrap()
}

fn expect_of(item: &Item) -> Expect {
    Expect {
        size_m: item.size_m,
        pivot: item.pivot,
        open: item.open,
        shared_uvs: item.shared_uvs,
        ..Expect::default()
    }
}

fn text(pack: &Loaded, file: &str) -> String {
    String::from_utf8(pack.read(file).unwrap()).unwrap()
}

/// Every built-in model is added to a project as a user would, and passes
/// the asset gate at the size its manifest says.
#[test]
fn every_built_in_model_passes_the_asset_gate() {
    let d = Dir::new("built-in");
    let pack = crate::library_built_in::pack();
    assert!(pack.pack.items.len() >= 20, "pack.json opens");
    assert!(!pack.pack.licence.is_empty());
    for item in &pack.pack.items {
        let picture = image::load_from_memory(&pack.thumbnail(item).unwrap()).unwrap();
        assert_eq!(picture.width(), THUMBNAIL, "{}", item.id);
        let files = add(&d.0, &pack, item, &item.id).unwrap();
        if item.kind != ItemKind::Model {
            continue;
        }
        let file = &files[0];
        let check = check_asset(&d.0.join(file), file, &expect_of(item)).unwrap();
        assert!(check.passed, "{}: {:?}", item.id, check.items);
        assert_eq!(check.facts["triangles"].as_u64(), item.triangles, "{}", item.id);
    }
}

/// Measures the built-in models and draws all the pictures again:
/// `cargo test -p bhippi-game record_the_built_in -- --ignored`.
#[test]
#[ignore = "writes library/pack.json and its pictures"]
fn record_the_built_in_pack() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("library");
    let d = Dir::new("record");
    let built = crate::library_built_in::pack();
    let mut pack = built.pack.clone();
    let mut bad = Vec::new();
    for item in &mut pack.items {
        let (model, paint) = match item.kind {
            ItemKind::Model => (text(&built, &item.files[0]), text(&built, &item.files[1])),
            // A material is shown on a ball on a foot.
            _ => (
                "bhippi-commands 1\nsphere position=[0, 0, 0.56] radius=0.45 segments=48 rings=24\n\
                 box position=[0, 0, 0.08] size=[0.7, 0.7, 0.16]\nunion\n"
                    .into(),
                format!(
                    "uv_unwrap resolution=1024\nbake resolution=512 curvature_radius=0.02\n{}",
                    text(&built, &item.files[0])
                ),
            ),
        };
        let name = format!("{}.png", item.id);
        match asset_tools::picture_of(&item.id, model, paint, THUMBNAIL) {
            Ok(p) => p.save(dir.join(&name)).unwrap(),
            Err(e) => {
                bad.push(format!("{}: {e:?}", item.id));
                continue;
            }
        }
        item.thumbnail = Some(name);
        if item.kind == ItemKind::Model {
            let file = add(&d.0, &built, item, &item.id).unwrap().remove(0);
            let expect = Expect { size_m: None, ..expect_of(item) };
            let check = check_asset(&d.0.join(&file), &file, &expect).unwrap();
            if !check.passed {
                bad.push(format!("{}: {:?}", item.id, check.items));
            }
            let part = |k: &str| check.facts["size_m"][k].as_f64().unwrap() as f32;
            item.size_m = Some(["x", "y_up", "z"].map(|k| (part(k) * 1000.0).round() / 1000.0));
            item.triangles = check.facts["triangles"].as_u64();
        }
    }
    std::fs::write(dir.join(MANIFEST), serde_json::to_string_pretty(&pack).unwrap() + "\n")
        .unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

fn manifest(licence: &str, file: &str) -> String {
    json!({
        "format": FORMAT, "version": 1, "name": "Test", "licence": licence,
        "items": [{ "id": "rug", "name": "Red rug", "kind": "texture", "tags": ["cloth"], "files": [file] }],
    })
    .to_string()
}

/// C31: no licence or no file: the pack is refused, with the reason, and the
/// others still work.
#[test]
fn a_pack_without_a_licence_or_a_file_is_refused() {
    let d = Dir::new("refused");
    for (pack, licence, file) in [
        ("good", "CC0-1.0", "rug.png"),
        ("free", " ", "rug.png"),
        ("gone", "CC0-1.0", "lost.png"),
        ("out", "CC0-1.0", "../good/rug.png"),
    ] {
        let dir = d.0.join(pack);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("rug.png"), b"x").unwrap();
        std::fs::write(dir.join(MANIFEST), manifest(licence, file)).unwrap();
    }
    std::fs::create_dir_all(d.0.join("torn")).unwrap();
    std::fs::write(d.0.join("torn").join(MANIFEST), "{ \"format\":").unwrap();
    let library = Library::open(Some(&d.0), None);
    let codes: Vec<(&str, &str)> = library
        .refused
        .iter()
        .map(|e| (e.location.split('/').next().unwrap(), e.code.as_str()))
        .collect();
    assert!(codes.contains(&("free", "no_licence")), "{codes:?}");
    assert!(codes.contains(&("gone", "missing_file")), "{codes:?}");
    assert!(codes.contains(&("torn", "bad_pack")), "{codes:?}");
    assert_eq!(codes.len(), 4, "{codes:?}");
    let found = library.search("rug", None, None);
    assert_eq!(found.iter().map(|(p, i)| full_id(p, i)).collect::<Vec<_>>(), ["good/rug"]);
}

/// Names come before tags; every word must fit; kinds narrow it.
#[test]
fn search_ranks_by_name_then_tag() {
    let library = Library::open(None, None);
    let ids = |q: &str, k| -> Vec<String> {
        library.search(q, k, None).iter().map(|(_, i)| i.id.clone()).collect()
    };
    assert_eq!(ids("chairs", None)[0], "chair");
    let barrels = ids("barrel", None);
    assert_eq!(barrels[0], "barrel", "the name counts more than the tag: {barrels:?}");
    assert!(barrels.contains(&"oil-drum".to_string()));
    assert_eq!(ids("wood medieval", None), ["barrel"]);
    assert!(ids("wood", Some(ItemKind::Material)).iter().all(|i| i.ends_with("wood")));
    assert!(ids("spaceship", None).is_empty());
    assert_eq!(ids("", None).len(), library.items().count());
}

/// The agent's way round: find, add, keep one's own, find it in another
/// project.
#[test]
fn an_agent_finds_adds_and_saves_assets() {
    let d = Dir::new("agent");
    let (yours, one, two) = (d.0.join("library"), d.0.join("one"), d.0.join("two"));
    std::fs::create_dir_all(&one).unwrap();
    std::fs::create_dir_all(&two).unwrap();
    let run = |root: &Path, name: &str, args: Value| call(Some(&yours), root, name, &args);

    let found = run(&one, "library_search", json!({ "query": "stool" })).unwrap();
    assert_eq!(said(&found)["items"][0]["item"], "starter/stool");
    assert_eq!(found.content[1]["type"], "image");
    let added =
        run(&one, "library_add", json!({ "item": "starter/stool", "name": "bar-stool" })).unwrap();
    assert_eq!(said(&added)["files"][0], "assets/models/bar-stool.glb");
    for end in [".glb", ".model.txt", ".paint.txt"] {
        assert!(one.join(format!("assets/models/bar-stool{end}")).is_file(), "{end}");
    }
    let credits = std::fs::read_to_string(one.join("docs/credits.md")).unwrap();
    assert!(credits.contains("bar-stool") && credits.contains("Free to use"), "{credits}");
    let again = run(&one, "library_add", json!({ "item": "stool", "name": "bar-stool" }));
    assert_eq!(again.unwrap_err().code, "file_exists");
    let wrong = run(&one, "library_add", json!({ "item": "stol" })).unwrap_err();
    assert_eq!(wrong.did_you_mean[0], "stool");

    let mut save = json!({
        "file": "assets/models/bar-stool.glb", "name": "Bar stool, mine", "licence": "",
        "tags": ["Bar"],
    });
    assert_eq!(run(&one, "library_save", save.clone()).unwrap_err().code, "no_licence");
    save["licence"] = json!("Own work");
    let saved = run(&one, "library_save", save.clone()).unwrap();
    assert_eq!(said(&saved)["saved"], "my-assets/bar-stool-mine");
    run(&one, "library_save", save).unwrap();

    let there = run(&two, "library_search", json!({ "query": "mine", "source": "yours" })).unwrap();
    let there = said(&there);
    assert_eq!(there["found"], 1, "saved twice, kept once: {there}");
    assert_eq!(there["items"][0]["editable"], true);
    assert_eq!(there["items"][0]["licence"], "Own work");
    let added = run(&two, "library_add", json!({ "item": "bar-stool-mine" })).unwrap();
    assert_eq!(said(&added)["files"].as_array().unwrap().len(), 3);

    // One that does not pass the gate stays out.
    std::fs::write(
        one.join("assets/models/sheet.glb"),
        asset_tools::glb_of(
            "sheet",
            "bhippi-commands 1\nplane position=[0, 0, 0] size=1\n".into(),
            String::new(),
        )
        .unwrap(),
    )
    .unwrap();
    let open = json!({ "file": "assets/models/sheet.glb", "name": "Sheet", "licence": "Own work" });
    assert_eq!(run(&one, "library_save", open).unwrap_err().code, "gate_failed");
}
