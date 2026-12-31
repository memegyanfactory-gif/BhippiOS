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
    assert!(pack.pack.items.len() >= 18, "pack.json opens");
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
            ItemKind::Model if item.files.len() == 2 => {
                (text(&built, &item.files[0]), text(&built, &item.files[1]))
            }
            ItemKind::Model => Default::default(),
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
        let drawn = if item.files[0].ends_with(".glb") {
            asset_tools::thumbnail(&dir.join(&item.files[0]), THUMBNAIL)
        } else {
            asset_tools::picture_of(&item.id, model, paint, THUMBNAIL)
        };
        match drawn {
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
    let mut found = library.search("rug", None, None);
    found.retain(|(p, _)| p.id != "materials");
    assert_eq!(found.iter().map(|(p, i)| full_id(p, i)).collect::<Vec<_>>(), ["good/rug"]);
}

/// Names come before tags; every word must fit; kinds narrow it.
#[test]
fn search_ranks_by_name_then_tag() {
    let library = Library::open(None, None);
    let ids = |q: &str, k| -> Vec<String> {
        library.search(q, k, None).iter().map(|(_, i)| i.id.clone()).collect()
    };
    assert!(ids("chairs", None)[0].contains("chair"));
    let barrels = ids("barrel", None);
    assert_eq!(barrels[0], "barrel", "the name counts more than the tag: {barrels:?}");
    assert!(barrels.contains(&"oil-drum".to_string()));
    assert_eq!(ids("wood medieval", None), ["barrel", "gothic-coffee-table"]);
    let woods = library.search("wood", Some(ItemKind::Material), None);
    assert!(woods.len() > 20 && woods.iter().all(|(_, i)| i.kind == ItemKind::Material));
    assert!(ids("xylophone", None).is_empty());
    assert_eq!(ids("", None).len(), library.items().count());
}

/// Who asks for a spaceship or a mailbox gets what the lists call spacecraft
/// and letterbox.
#[test]
fn everyday_words_find_what_the_lists_call_otherwise() {
    let library = Library::open(None, None);
    let ids = |q: &str| -> Vec<String> {
        library.search(q, None, None).iter().map(|(p, i)| full_id(p, i)).collect()
    };
    for (asked, called) in ALSO {
        let (found, wanted) = (ids(asked), ids(called));
        assert!(!wanted.is_empty(), "nothing is called {called}");
        let gone: Vec<_> = wanted.iter().filter(|w| !found.contains(w)).collect();
        assert!(gone.is_empty(), "{asked} does not find {gone:?}");
    }
    assert!(ids("spaceships").contains(&"vehicles/cruiser-space".to_string()));
    assert_eq!(ids("aeroplanes").len(), ids("airplane").len());
    assert!(ids("old street light").iter().any(|i| i == "street/lamp-post-old"));
}

/// Models kept as command lists, as an own pack.
fn recipes_to(own: &Path) {
    let to = own.join("props");
    std::fs::create_dir_all(&to).unwrap();
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/recipes/props");
    for file in std::fs::read_dir(from).unwrap().map(|f| f.unwrap().path()) {
        std::fs::copy(&file, to.join(file.file_name().unwrap())).unwrap();
    }
}

/// The agent's way round: find, add, keep one's own, find it in another
/// project.
#[test]
fn an_agent_finds_adds_and_saves_assets() {
    let d = Dir::new("agent");
    let (yours, one, two) = (d.0.join("library"), d.0.join("one"), d.0.join("two"));
    std::fs::create_dir_all(&one).unwrap();
    std::fs::create_dir_all(&two).unwrap();
    recipes_to(&yours);
    let run = |root: &Path, name: &str, args: Value| call(Some(&yours), root, name, &args);

    let args = json!({ "query": "stool", "source": "yours" });
    let found = run(&one, "library_search", args).unwrap();
    assert_eq!(said(&found)["items"][0]["item"], "props/stool");
    assert_eq!(found.content[1]["type"], "image");
    let added =
        run(&one, "library_add", json!({ "item": "props/stool", "name": "bar-stool" })).unwrap();
    assert_eq!(said(&added)["files"][0], "assets/models/bar-stool.glb");
    for end in [".glb", ".model.txt", ".paint.txt"] {
        assert!(one.join(format!("assets/models/bar-stool{end}")).is_file(), "{end}");
    }
    let credits = std::fs::read_to_string(one.join("docs/credits.md")).unwrap();
    assert!(credits.contains("bar-stool") && credits.contains("Free to use"), "{credits}");
    let again = run(&one, "library_add", json!({ "item": "props/stool", "name": "bar-stool" }));
    assert_eq!(again.unwrap_err().code, "file_exists");
    let wrong = run(&one, "library_add", json!({ "item": "stol" })).unwrap_err();
    assert!(wrong.did_you_mean[0].contains("stool"), "{:?}", wrong.did_you_mean);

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
            String::new(),
        )
        .unwrap(),
    )
    .unwrap();
    let open = json!({ "file": "assets/models/sheet.glb", "name": "Sheet", "licence": "Own work" });
    assert_eq!(run(&one, "library_save", open).unwrap_err().code, "gate_failed");
}

#[test]
fn cc0_models_load_with_textures_and_credits() {
    let dir = Dir::new("cc0");
    let library = Library::open(None, None);
    for id in ["avocado", "lantern"] {
        let hits = library.search(id, Some(ItemKind::Model), Some(Source::BuiltIn));
        let (pack, item) = hits.into_iter().find(|(p, i)| p.id == "cc0" && i.id == id).unwrap();
        assert!(pack.licence(item).contains("CC0"));
        assert_eq!(
            image::load_from_memory(&pack.thumbnail(item).unwrap()).unwrap().width(),
            THUMBNAIL
        );
        let files = add(&dir.0, pack, item, id).unwrap();
        let mut model = bhippi_formats::read(&dir.0.join(&files[0])).unwrap();
        model.decode_textures();
        assert!(model.textures.iter().any(|t| t.width > 0 && t.height > 0));
        assert_eq!(
            model.meshes.iter().map(|m| m.indices.len() as u64 / 3).sum::<u64>(),
            item.triangles.unwrap()
        );
        assert!(
            std::fs::read_to_string(dir.0.join("docs/credits.md"))
                .unwrap()
                .contains(item.source.as_ref().unwrap())
        );
    }
}

#[test]
fn agent_can_page_and_preview_without_writing() {
    let dir = Dir::new("preview");
    let run = |name, args: Value| call(None, &dir.0, name, &args).map(|o| said(&o));
    let mut offset = 0;
    let mut ids = std::collections::BTreeSet::new();
    loop {
        let result = run("library_search", json!({"offset":offset})).unwrap();
        for item in result["items"].as_array().unwrap() {
            assert!(ids.insert(item["item"].as_str().unwrap().to_owned()));
        }
        let Some(next) = result["next_offset"].as_u64() else {
            assert_eq!(ids.len(), result["found"].as_u64().unwrap() as usize);
            break;
        };
        assert!(next > offset);
        offset = next;
    }
    assert!(offset > 0);
    let id = ids.iter().find(|i| i.ends_with("avocado")).unwrap();
    let preview = json!({"item":id,"dry_run":true});
    let result = run("library_add", preview.clone()).unwrap();
    assert!(result["origin"].as_str().unwrap().contains("KhronosGroup"));
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
    let added = run("library_add", json!({"item":id})).unwrap();
    assert_eq!(added["files"], result["files"]);
    assert_eq!(run("library_add", preview).unwrap_err().code, "file_exists");
}

#[test]
#[ignore = "regenerate the surface pack thumbnails"]
fn record_surface_pack() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("library");
    let pack = crate::library_built_in::surfaces();
    assert_eq!(pack.pack.items.len(), 4);
    for item in &pack.pack.items {
        let path = root.join(item.thumbnail.as_ref().unwrap());
        if item.kind == ItemKind::Texture {
            image::open(root.join(&item.files[0]))
                .unwrap()
                .thumbnail(THUMBNAIL, THUMBNAIL)
                .save(path)
                .unwrap();
            continue;
        }
        let model = "bhippi-commands 1\nsphere position=[0, 0, 0.56] radius=0.45 segments=48 rings=24\nbox position=[0, 0, 0.08] size=[0.7, 0.7, 0.16]\nunion\n";
        let paint = format!(
            "uv_unwrap resolution=1024\nbake resolution=512 curvature_radius=0.02\n{}",
            text(&pack, &item.files[0])
        );
        asset_tools::picture_of(&item.id, model.into(), paint, THUMBNAIL)
            .unwrap()
            .save(path)
            .unwrap();
    }
}

#[test]
fn rock_wall_maps_keep_roles_after_rename() {
    let dir = Dir::new("rock-wall");
    let library = Library::open(None, None);
    let (pack, item) = library.search("rock wall", Some(ItemKind::Texture), None)[0];
    let mut args = json!({"item":full_id(pack,item),"name":"cliff","dry_run":true});
    let preview = said(&call(None, &dir.0, "library_add", &args).unwrap());
    assert!(!dir.0.join("assets").exists());
    args["dry_run"] = json!(false);
    let result = said(&call(None, &dir.0, "library_add", &args).unwrap());
    assert_eq!(preview["maps"], result["maps"]);
    assert_eq!(result["maps"].as_object().unwrap().len(), 5);
    for role in ["base_color", "normal_opengl", "roughness", "occlusion", "height_displacement"] {
        let map = &result["maps"][role];
        assert_eq!(map["color_space"], if role == "base_color" { "sRGB" } else { "linear" });
        let path = map["file"].as_str().unwrap();
        assert!(path.starts_with("assets/textures/cliff-"));
        assert_eq!(image::image_dimensions(dir.0.join(path)).unwrap(), (1024, 1024));
    }
    assert!(result["licence"].as_str().unwrap().contains("CC0"));
}

#[test]
fn surface_recipes_are_visible_to_agents() {
    let dir = Dir::new("surface-recipes");
    let found = said(
        &call(None, &dir.0, "library_search", &json!({"query":"flow","kind":"material"})).unwrap(),
    );
    let items = found["items"].as_array().unwrap();
    let library = Library::open(None, None);
    // The layered materials have a pack and tools of their own.
    let own = |row: &&Value| !row["item"].as_str().unwrap().starts_with("materials/");
    let items: Vec<&Value> = items.iter().filter(own).collect();
    assert_eq!(items.len(), 3);
    for row in items {
        assert_eq!(row["editable"], true);
        let (pack, item) = library.find(row["item"].as_str().unwrap()).unwrap();
        assert_eq!(
            image::load_from_memory(&pack.thumbnail(item).unwrap()).unwrap().width(),
            THUMBNAIL
        );
        let files = add(&dir.0, pack, item, &item.id).unwrap();
        assert!(std::fs::read_to_string(dir.0.join(&files[0])).unwrap().contains("kind=flow"));
    }
}

/// G3.38, against the real site: `cargo test -p bhippi-game --lib poly_haven -- --ignored`.
/// `BHIPPI_FETCH=<id>:<kind>` tries another asset.
#[test]
#[ignore = "downloads from polyhaven.com"]
fn a_poly_haven_asset_arrives_with_its_source_and_licence() {
    let root = std::env::temp_dir().join(format!("bhippi-fetch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let asked = std::env::var("BHIPPI_FETCH").unwrap_or_else(|_| "rock_wall_02:texture".into());
    let (id, kind) = asked.split_once(':').unwrap();
    let out = fetch_cc0(&root, id, kind).unwrap();
    let facts: Value = serde_json::from_str(out.content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(facts["licence"], "CC0-1.0");
    let manifest =
        std::fs::read_to_string(project_dir(&root).join(OWN_PACK).join(MANIFEST)).unwrap();
    assert!(manifest.contains("CC0-1.0"), "{manifest}");
    assert!(manifest.contains(&format!("https://polyhaven.com/a/{id}")), "{manifest}");
    println!("{facts}\n{manifest}");
    // It goes into the project like any other item, with its credit.
    let item = facts["item"].as_str().unwrap();
    let added = said(&call(None, &root, "library_add", &json!({ "item": item })).unwrap());
    println!("{added}");
    if let Ok(to) = std::env::var("BHIPPI_SHOW") {
        let pack = project_dir(&root).join(OWN_PACK).join(item.rsplit('/').next().unwrap());
        std::fs::copy(pack.join("thumbnail.png"), Path::new(&to).join(format!("{id}.png")))
            .unwrap();
    }
    assert!(std::fs::read_to_string(root.join("docs/credits.md")).unwrap().contains(id));
    if kind == "texture" {
        assert_eq!(added["maps"].as_object().unwrap().len(), 5, "{added}");
    }
    // A second time it is already there, and nothing is downloaded over it.
    assert!(fetch_cc0(&root, id, kind).is_err());
    assert!(fetch_cc0(&root, "../etc", "texture").is_err());
    std::fs::remove_dir_all(root).ok();
}

/// Two maps of a small surface, as a download brings them.
fn surface_parts(id: &str) -> Vec<(String, Vec<u8>)> {
    let mut jpg = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([120, 90, 60]))
        .write_to(&mut jpg, image::ImageFormat::Jpeg)
        .unwrap();
    let item = id_of(&scan_name(id, "texture"));
    ["diff", "rough"].map(|end| (format!("{item}-{end}.jpg"), jpg.get_ref().clone())).into()
}

/// Fetches that end together each keep their files and their place in the
/// manifest, and leave no temporary folder.
#[test]
fn fetches_at_the_same_time_are_all_kept() {
    let d = Dir::new("together");
    let library = project_dir(&d.0);
    let ids: Vec<String> = (0..8).map(|i| format!("rock_{i}")).collect();
    let start = std::sync::Barrier::new(ids.len());
    std::thread::scope(|s| {
        for id in &ids {
            let (library, start) = (&library, &start);
            s.spawn(move || {
                let parts = surface_parts(id);
                start.wait();
                store_scan(library, id, "texture", ItemKind::Texture, &parts).unwrap();
            });
        }
    });
    let pack = read_pack(&library.join(OWN_PACK)).unwrap();
    assert_eq!(pack.items.len(), ids.len());
    for id in &ids {
        assert!(has_item(&library, &id_of(&scan_name(id, "texture"))).unwrap(), "{id}");
    }
    let left: Vec<_> =
        std::fs::read_dir(&library).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, [OWN_PACK], "no temporary folder stays");
}

/// A folder without its line in the manifest does not stop a new download.
#[test]
fn already_downloaded_is_read_from_the_manifest() {
    let d = Dir::new("orphan");
    let library = project_dir(&d.0);
    let item = id_of(&scan_name("rock_wall", "texture"));
    std::fs::create_dir_all(library.join(OWN_PACK).join(&item)).unwrap();
    assert!(!has_item(&library, &item).unwrap());
    let parts = surface_parts("rock_wall");
    let full = store_scan(&library, "rock_wall", "texture", ItemKind::Texture, &parts).unwrap();
    assert!(Library::open(None, Some(&d.0)).find(&full).is_ok());
    // Now it is there: the answer comes before anything is downloaded.
    let e = fetch_cc0(&d.0, "rock_wall", "texture").unwrap_err();
    assert!(e.message.contains("Already downloaded"), "{e:?}");
}

#[test]
fn scan_sidecars_are_embedded_or_refused() {
    let mut doc = json!({"buffers":[{"uri":"a.bin"}],"images":[{"uri":"textures/a.jpg"}]});
    assert!(embed_scan(&mut doc.clone(), |_| Err("missing".into())).is_err());
    embed_scan(&mut doc, |_| Ok(vec![1, 2, 3])).unwrap();
    assert_eq!(doc["images"][0]["uri"], "data:image/jpeg;base64,AQID");
    assert_eq!(doc["buffers"][0]["uri"], "data:application/octet-stream;base64,AQID");
}

#[test]
fn a_scan_is_lifted_onto_the_ground() {
    let mut doc =
        json!({ "nodes": [{ "mesh": 0 }, { "mesh": 1 }], "scenes": [{ "nodes": [0, 1] }] });
    lift(&mut doc, 0.25);
    assert_eq!(doc["scenes"][0]["nodes"], json!([2]));
    assert_eq!(doc["nodes"][2]["children"], json!([0, 1]));
    assert_eq!(doc["nodes"][2]["translation"], json!([0.0, 0.25, 0.0]));
}

/// G4-D7: placing again reuses the imported copy and credits it once; an
/// edited copy is kept and the next one gets a number.
#[test]
fn placing_twice_imports_once_and_never_replaces_an_edited_copy() {
    let d = Dir::new("place");
    let own = d.0.join("own");
    recipes_to(&own);
    let library = Library::open(Some(&own), None);
    let credits = || std::fs::read_to_string(d.0.join("docs/credits.md")).unwrap();
    let (first, written) = add_to_place(&d.0, &library, "props/chair").unwrap();
    assert_eq!(first, "assets/models/chair.glb");
    assert_eq!(written.last().unwrap(), &("docs/credits.md".to_string(), None));
    let before = credits();
    assert_eq!(before.matches("- chair: ").count(), 1);

    let (again, written) = add_to_place(&d.0, &library, "props/chair").unwrap();
    assert_eq!((again, written.len()), (first, 0));
    assert_eq!(credits(), before);

    let mine = d.0.join("assets/models/chair.model.txt");
    std::fs::write(&mine, "my own").unwrap();
    let (next, written) = add_to_place(&d.0, &library, "props/chair").unwrap();
    assert_eq!(next, "assets/models/chair-2.glb");
    assert_eq!(written.last().unwrap().1.as_deref(), Some(before.as_str()));
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), "my own");
    assert_eq!(add_to_place(&d.0, &library, "starter/nothing").unwrap_err().code, "unknown_item");
}

/// G3.40, G3.41: everything built in has a shelf and a style, and the search
/// narrows by both.
#[test]
fn items_are_found_by_category_and_style() {
    let d = Dir::new("shelves");
    let library = Library::open(None, None);
    for (p, i) in library.items() {
        assert!(!i.category.is_empty() && i.style.is_some(), "{}", full_id(p, i));
        assert!(i.category.split('/').all(good_id), "{}: {}", full_id(p, i), i.category);
        assert!(good_id(&i.id), "{}", i.id);
        assert_eq!(i.files.is_empty(), i.online.is_some(), "{}", full_id(p, i));
    }
    let scans = library.packs.iter().find(|p| p.id == "polyhaven").unwrap();
    assert!(scans.pack.items.len() > 400 && scans.pack.licence.starts_with("CC0"));
    let run = |args: Value| said(&call(None, &d.0, "library_search", &args).unwrap());
    let all = run(json!({}));
    assert!(all["categories"]["nature"].as_u64().unwrap() > 20, "{all}");
    let chairs = run(json!({ "category": "chairs" }));
    assert!(chairs["found"].as_u64().unwrap() > 10);
    for i in chairs["items"].as_array().unwrap() {
        assert!(i["category"].as_str().unwrap().ends_with("/chairs"), "{i}");
    }
    let beds = run(json!({ "category": "furniture/beds", "style": "realistic" }));
    assert_eq!(beds["found"], 12, "{beds}");
    let wrong = call(None, &d.0, "library_search", &json!({ "style": "realistc" })).unwrap_err();
    assert_eq!(wrong.did_you_mean, ["realistic"]);
    // Looking first downloads nothing.
    let look = json!({ "item": "polyhaven/armchair-01", "dry_run": true });
    let look = said(&call(None, &d.0, "library_add", &look).unwrap());
    assert_eq!(look["downloads_from"], "https://polyhaven.com/a/ArmChair_01");
    assert!(!d.0.join(".bhippi").exists());
}

/// G3.41, against the real site: one download serves both ways of adding.
#[test]
#[ignore = "downloads from polyhaven.com"]
fn a_catalogue_model_is_downloaded_when_added() {
    let d = Dir::new("online");
    let id = "polyhaven/armchair-01";
    let out = said(
        &call(None, &d.0, "library_add", &json!({ "item": id, "name": "old-chair" })).unwrap(),
    );
    let file = out["files"][0].as_str().unwrap();
    assert!(file.starts_with("assets/models/old-chair."), "{out}");
    let library = Library::open(None, Some(&d.0));
    let (_, item) = library.find(id).unwrap();
    let check = check_asset(
        &d.0.join(file),
        file,
        &Expect { open: true, shared_uvs: true, ..Expect::default() },
    )
    .unwrap();
    let size = check.facts["size_m"]["y_up"].as_f64().unwrap() as f32;
    assert!((size - item.size_m.unwrap()[1]).abs() < 0.03, "{size} {:?}", item.size_m);
    let (first, written) = add_to_place(&d.0, &library, id).unwrap();
    assert!(d.0.join(&first).is_file() && !written.is_empty());
    assert!(add_to_place(&d.0, &library, id).unwrap().1.is_empty(), "used again");
    let credits = std::fs::read_to_string(d.0.join("docs/credits.md")).unwrap();
    assert!(credits.contains("https://polyhaven.com/a/ArmChair_01"), "{credits}");
}

/// G3.42: a ready person is settings only; adding it makes the model, which
/// `character_make` can go on changing.
#[test]
fn a_ready_person_is_made_when_added() {
    let d = Dir::new("people");
    let pack = crate::library_built_in::people();
    assert!(pack.pack.items.len() >= 16, "people.json opens");
    for item in &pack.pack.items {
        let settings: bhippi_character::Settings =
            serde_json::from_str(&text(&pack, &item.files[0])).unwrap();
        settings.check().unwrap_or_else(|w| panic!("{}: {w:?}", item.id));
        let picture = image::load_from_memory(&pack.thumbnail(item).unwrap()).unwrap();
        assert_eq!(picture.width(), THUMBNAIL, "{}", item.id);
    }
    let item = pack.pack.items.iter().find(|i| i.id == "swimmer").unwrap();
    let files = add(&d.0, &pack, item, "sam").unwrap();
    assert_eq!(files, ["assets/models/sam.glb", "assets/models/sam.character.json"]);
    let model = bhippi_formats::read(&d.0.join(&files[0])).unwrap();
    assert_eq!(model.stats.triangles as u64, item.triangles.unwrap());
    assert!(model.clips.iter().any(|c| c.name == "walk"));
    assert_eq!(add(&d.0, &pack, item, "sam").unwrap_err().code, "file_exists");
    let change = json!({ "file": files[1], "hair": "bald", "dry_run": true });
    assert!(crate::character_tools::call(&d.0, &change).is_ok());
}

/// G3.48f: the program has the settings of every vehicle on the list with all
/// they build on, and the list says of each what its settings say.
#[test]
fn every_vehicle_on_the_list_is_in_the_program() {
    const FLEET: [&str; 14] = [
        "sports",
        "cars",
        "offroad",
        "trucks",
        "bikes",
        "army",
        "planes",
        "jets",
        "helicopters",
        "space",
        "flying",
        "boats",
        "ships",
        "machines",
    ];
    let pack = library_vehicles::pack();
    assert!(pack.pack.items.len() >= 12, "vehicles.json opens");
    let mut last = 0;
    for item in &pack.pack.items {
        let spec =
            library_vehicles::read(&item.files[0]).unwrap_or_else(|e| panic!("{}: {e}", item.id));
        let shelf = item.category.strip_prefix("vehicles/").unwrap();
        assert_eq!(
            (spec.name.as_str(), spec.category.as_str()),
            (item.name.as_str(), shelf),
            "{}: run tools/library/vehicles.py",
            item.id
        );
        let at = FLEET.iter().position(|s| *s == shelf).unwrap();
        assert!(at >= last, "{}: the shelves are in the fleet's order", item.id);
        last = at;
        assert!(item.triangles.is_some() && item.size_m.is_some(), "{}", item.id);
        assert!(item.tags.iter().any(|t| t == "vehicle"), "{}", item.id);
        let picture = pack.thumbnail(item).unwrap();
        assert!(picture.starts_with(b"\x89PNG"), "{}: the app shows PNGs", item.id);
        assert_eq!(image::load_from_memory(&picture).unwrap().width(), THUMBNAIL, "{}", item.id);
    }
    assert!(library_vehicles::read("nothing.vehicle.json").is_err());
}

/// G3.48f: vehicles are found by kind and by shelf, with what moves on them.
#[test]
fn vehicles_are_found_by_their_shelves() {
    let d = Dir::new("vehicle-shelves");
    let run = |args: Value| said(&call(None, &d.0, "library_search", &args).unwrap());
    let all = run(json!({ "category": "vehicles" }));
    // Other packs have a few vehicles too; ours come first.
    let ours = library_vehicles::pack().pack.items.len();
    let found = all["found"].as_u64().unwrap() as usize;
    assert!(found >= ours, "{found}");
    let shelves: Vec<(&str, usize)> = (all["shelves"].as_array().unwrap().iter())
        .map(|s| s.as_str().unwrap().split_once(": ").unwrap())
        .map(|(shelf, n)| (shelf, n.parse().unwrap()))
        .collect();
    assert_eq!(shelves[0].0, "vehicles/sports", "{shelves:?}");
    assert_eq!(shelves.iter().map(|s| s.1).sum::<usize>(), found, "{shelves:?}");
    let jets = run(json!({ "category": "vehicles/jets" }));
    assert!(jets["shelves"].is_null() && jets["found"].as_u64().unwrap() > 0, "{jets}");
    let jet = &run(json!({ "query": "delta fighter jet" }))["items"][0];
    assert_eq!(jet["item"], "vehicles/jet-delta");
    let has = |key: &str, what: &str| jet[key].as_array().unwrap().iter().any(|n| n == what);
    assert!(has("moves", "Landing gear") && has("moves", "Canards"), "a pair by one name: {jet}");
    assert!(has("views", "Cockpit"), "{jet}");
    assert_eq!(run(json!({ "query": "cars" }))["categories"], Value::Null);
    let wrong = json!({ "item": "vehicles/jet-delta", "pictures": 100 });
    assert_eq!(call(None, &d.0, "library_add", &wrong).unwrap_err().location, "pictures");
}

/// G3.48f: the settings stay in the program; the project gets the model, and
/// placing it once more uses that one.
#[test]
fn a_vehicle_is_made_when_added() {
    let d = Dir::new("vehicle");
    let args = json!({ "item": "vehicles/formula", "pictures": 256 });
    let look = json!({ "item": "vehicles/formula", "dry_run": true });
    let look = said(&call(None, &d.0, "library_add", &look).unwrap());
    let file = "assets/models/formula.glb";
    assert_eq!(look["files"], json!([file]));
    assert!(!d.0.join("assets").exists(), "looking makes nothing");
    let out = said(&call(None, &d.0, "library_add", &args).unwrap());
    assert_eq!(out["files"], json!([file]));
    let library = Library::open(None, None);
    let (pack, item) = library.find("vehicles/formula").unwrap();

    // What the plan is told is what the gate needs.
    let plan = &out["plan"];
    let expect = Expect {
        triangles: plan["triangles"].as_u64().unwrap(),
        pivot: serde_json::from_value(plan["pivot"].clone()).unwrap(),
        ..expect_of(item)
    };
    assert_eq!((plan["open"].as_bool(), plan["shared_uvs"].as_bool()), (Some(true), Some(true)));
    let check = check_asset(&d.0.join(file), file, &expect).unwrap();
    assert!(check.passed, "{:?}", check.items);
    println!("{:?}", check.notes);
    let model = bhippi_formats::read(&d.0.join(file)).unwrap();
    let listed = item.triangles.unwrap() as f64;
    assert!((model.stats.triangles as f64 / listed - 1.0).abs() < 0.1, "{listed}");
    assert!(model.bones.iter().any(|b| b.name == "wheel_fl"));
    let coloured = model.materials.iter().find(|m| m.name == "paint").unwrap();
    assert_eq!(model.textures[coloured.base_color_texture.unwrap()].width, 256);
    let bytes = std::fs::read(d.0.join(file)).unwrap();
    assert!(!bytes.windows(6).any(|w| w.eq_ignore_ascii_case(b"bhippi")), "no maker's name");

    assert_eq!(call(None, &d.0, "library_add", &args).unwrap_err().code, "file_exists");
    let (again, written) = add_to_place(&d.0, &library, "vehicles/formula").unwrap();
    assert_eq!((again.as_str(), written.len()), (file, 0));
    // A file that only has the name is not taken for it.
    assert!(credited(&d.0, pack, item, "formula") && !credited(&d.0, pack, item, "form"));
    std::fs::write(d.0.join("docs/credits.md"), "- formula: \"Milk\" from Kitchen\n").unwrap();
    assert!(!credited(&d.0, pack, item, "formula"));
}

/// U61.2: an agent sees a vehicle from all sides and its seats, with what
/// moves, its lamps and what can be changed; a changed one looks changed.
#[test]
fn a_vehicle_is_seen_and_changed_before_it_is_taken() {
    let d = Dir::new("vehicle-look");
    let run = |tool: &str, args: Value| call(None, &d.0, tool, &args);
    let picture = |out: &ToolOutput| -> RgbaImage {
        use base64::Engine as _;
        let data = out.content.iter().find_map(|c| c["data"].as_str()).unwrap();
        let data = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
        image::load_from_memory(&data).unwrap().to_rgba8()
    };
    let item = "vehicles/formula";
    let out = run("library_look", json!({ "item": item })).unwrap();
    let (facts, before) = (said(&out), picture(&out));
    assert!(facts["triangles"].as_u64().unwrap() > 50_000, "{facts}");
    assert!(before.height() >= 560 && before.width() == 1320, "{:?}", before.dimensions());
    let can = &facts["can_change"];
    assert!(can["paint"]["color"].as_str().unwrap().starts_with('#'), "{can}");
    assert!(can["how"].is_string() && !can["parts"].as_array().unwrap().is_empty(), "{can}");
    assert!(!d.0.join("assets").exists(), "looking writes nothing");

    // Green all over: the picture says so, and so does the file.
    let green = json!({ "paint": { "color": "#0fae2c" }, "livery": [], "wear": { "level": 0 } });
    let out = run("library_look", json!({ "item": item, "changes": green })).unwrap();
    assert_eq!(said(&out)["can_change"]["paint"]["color"], "#0fae2c");
    let greens = |p: &RgbaImage| {
        let is = |c: &Rgba<u8>| c[1] > 60 && c[1] > c[0].saturating_mul(2) && c[1] > c[2];
        p.pixels().filter(|c| is(c)).count()
    };
    let (was, is) = (greens(&before), greens(&picture(&out)));
    assert!(is > was + 5_000, "{was} green points before, {is} after");

    let mine = json!({ "item": item, "name": "racer", "pictures": 256, "changes": green });
    let files = said(&run("library_add", mine).unwrap())["files"].clone();
    let own = "assets/models/racer.vehicle.json";
    assert_eq!(files, json!(["assets/models/racer.glb", own]));
    let kept: Value =
        serde_json::from_str(&std::fs::read_to_string(d.0.join(own)).unwrap()).unwrap();
    assert_eq!((&kept["from"], &kept["livery"]), (&json!("formula"), &json!([])));
    let glb = |name: &str| std::fs::read(d.0.join(format!("assets/models/{name}.glb"))).unwrap();
    let first = glb("racer");
    // Once more under the same name: that one changes, with one credit.
    let blue = json!({ "paint": { "color": "#1030c0" } });
    let again = json!({ "item": item, "name": "racer", "pictures": 256, "changes": blue });
    run("library_add", again).unwrap();
    assert!(glb("racer") != first);
    let credits = std::fs::read_to_string(d.0.join("docs/credits.md")).unwrap();
    assert_eq!(credits.matches("- racer:").count(), 1, "{credits}");
}

/// U61.2: what cannot be is told in words that help, and nothing is made.
#[test]
fn changes_that_cannot_be_are_told() {
    let d = Dir::new("vehicle-wrong");
    let wrong = |changes: Value| {
        let args = json!({ "item": "vehicles/formula", "changes": changes });
        call(None, &d.0, "library_add", &args).unwrap_err()
    };
    assert_eq!(wrong(json!("red")).code, "bad_argument");
    assert_eq!(wrong(json!({ "from": "sedan-sport" })).code, "bad_argument");
    assert_eq!(wrong(json!({ "quad": 0.0001 })).code, "bad_argument");
    let e = wrong(json!({ "colour": "red" }));
    assert!(e.code == "bad_changes" && e.message.contains("colour"), "{e:?}");
    let e = wrong(json!({ "parts-": ["no such part"] }));
    assert!(e.message.contains("no such part") && e.fix.contains("library_look"), "{e:?}");
    let raw = json!({ "item": "starter/raw-wood" });
    assert_eq!(call(None, &d.0, "library_look", &raw).unwrap_err().code, "not_made");
    assert!(!d.0.join("assets").exists() && !d.0.join("docs").exists());
}

fn png_of(out: &ToolOutput, name: &str) -> RgbaImage {
    use base64::Engine as _;
    let data = out.content.iter().find_map(|c| c["data"].as_str()).unwrap();
    let data = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
    if let Ok(dir) = std::env::var("BHIPPI_SHOW") {
        std::fs::write(format!("{dir}/{name}.png"), &data).unwrap();
    }
    image::load_from_memory(&data).unwrap().to_rgba8()
}

/// U63: buildings, roads, stones, furniture and plants are in the program
/// with their settings and a picture; what they replace is still found by
/// the old name.
#[test]
fn every_piece_on_the_lists_is_in_the_program() {
    let mut all = 0;
    for pack in crate::library_pieces::packs() {
        assert!(!pack.pack.items.is_empty(), "{} opens", pack.id);
        for item in &pack.pack.items {
            let of = library_made::Maker::of(&item.files[0]).unwrap();
            assert!(of.has(&item.files[0]), "{}: {}", item.id, item.files[0]);
            let picture = pack.thumbnail(item).unwrap_or_else(|| panic!("{}: no picture", item.id));
            assert!(image::load_from_memory(&picture).is_ok(), "{}", item.id);
            assert!(item.triangles.is_some() && item.size_m.is_some(), "{}", item.id);
            all += 1;
        }
    }
    assert!(all > 240, "{all}");
    let library = Library::open(None, None);
    for old in ["chair", "stool", "table", "shelf", "bench", "lamp-post"] {
        for id in [old.to_string(), format!("starter/{old}")] {
            let (_, item) = library.find(&id).unwrap();
            assert!(item.style.is_some() && item.id != old, "{id}: {}", item.id);
        }
    }
}

/// U63: an agent finds a piece, looks at it, changes it, and takes it; what
/// it added is as it asked for.
#[test]
fn pieces_are_seen_changed_and_taken() {
    let d = Dir::new("pieces");
    let run = |tool: &str, args: Value| call(None, &d.0, tool, &args);
    let tall = |file: &str| {
        let m = bhippi_formats::read(&d.0.join(file)).unwrap();
        let all = m.meshes.iter().flat_map(|m| &m.positions);
        let (lo, hi) = all.fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
            ([0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k])))
        });
        [0, 1, 2].map(|k| hi[k] - lo[k])
    };
    // A house with one more floor.
    let found = said(&run("library_search", json!({ "query": "victorian house" })).unwrap());
    assert_eq!(found["items"][0]["item"], "buildings/house-victorian", "{found}");
    let house = "buildings/house-victorian";
    let out = run("library_look", json!({ "item": house })).unwrap();
    png_of(&out, "house");
    let facts = said(&out);
    assert_eq!(facts["can_change"]["blocks"][0]["floors"], json!([3.2, 3.0, 2.7]), "{facts}");
    let more = json!({
        "blocks.0.floors": [3.2, 3.0, 2.9, 2.7],
        "rows": { "front.3": ["window", "window", "window"] },
    });
    png_of(
        &run("library_look", json!({ "item": house, "changes": more })).unwrap(),
        "house-one-more",
    );
    let add = |item: &str, name: &str, changes: Value| {
        let args = json!({ "item": item, "name": name, "pictures": 256, "changes": changes });
        said(&run("library_add", args).unwrap())["files"][0].as_str().unwrap().to_string()
    };
    let (was, is) = (tall(&add(house, "house", json!({}))), tall(&add(house, "tall", more)));
    assert!((is[1] - was[1] - 2.9).abs() < 0.3, "{was:?} {is:?}");
    assert!(d.0.join("assets/models/tall.building.json").is_file());

    // A wider bed.
    let bed = "furniture/furniture-bed-boards";
    let was = tall(&add(bed, "bed", json!({})));
    let wide = json!({ "parts.0.with.w": 1.8 });
    png_of(&run("library_look", json!({ "item": bed, "changes": wide })).unwrap(), "bed-wide");
    let is = tall(&add(bed, "wide-bed", wide));
    // The frame grows by 0.4 m; the quilt that hangs over it hides some of it.
    assert!(is[0] - was[0] > 0.2 && is[1] == was[1], "{was:?} {is:?}");

    // What is not there is told, and nothing is made.
    let e =
        run("library_add", json!({ "item": bed, "name": "x", "changes": { "parts.9.with.w": 2 } }))
            .unwrap_err();
    assert!(!e.message.is_empty() && !d.0.join("assets/models/x.glb").exists(), "{e:?}");
}

/// U63: another season, and a light one for a wood.
#[test]
fn a_plant_has_seasons_and_a_light_version() {
    let d = Dir::new("plant");
    let run = |tool: &str, args: Value| call(None, &d.0, tool, &args);
    let birch = "plants/birch";
    let green = png_of(&run("library_look", json!({ "item": birch })).unwrap(), "birch");
    let autumn = json!({ "item": birch, "changes": { "season": "autumn" } });
    let gold = png_of(&run("library_look", autumn).unwrap(), "birch-autumn");
    let warm =
        |p: &RgbaImage| p.pixels().filter(|c| c[0] > 70 && c[0] > c[1].saturating_add(12)).count();
    assert!(warm(&gold) > warm(&green) + 5_000, "{} {}", warm(&green), warm(&gold));
    let args = json!({ "item": birch, "name": "far-birch", "light": true });
    let out = said(&run("library_add", args).unwrap());
    let light = bhippi_formats::read(&d.0.join(out["files"][0].as_str().unwrap())).unwrap();
    assert!(light.stats.triangles <= 8_000, "{}", light.stats.triangles);
}

/// G3.55b: every material has its tile with a picture and is one that can be
/// laid on; who tries to put one in a scene by itself hears how it is done.
#[test]
fn materials_have_a_shelf_and_go_on_things() {
    let known = &bhippi_material::Library::built_in().materials;
    let shelf = crate::materials::shelf();
    assert_eq!(shelf.pack.items.len(), known.len(), "tools/library/pieces.py writes the list");
    for item in &shelf.pack.items {
        assert!(known.contains_key(&item.id), "{}", item.id);
        assert!(item.category.starts_with("materials/"), "{}: {}", item.id, item.category);
        let picture = shelf.thumbnail(item).unwrap_or_else(|| panic!("{}: no picture", item.id));
        assert!(picture.starts_with(b"\x89PNG"), "{}", item.id);
        assert_eq!(crate::materials::of(&shelf, item), Some(item.id.as_str()));
    }
    let d = Dir::new("looks-shelf");
    let run = |tool: &str, args: Value| call(None, &d.0, tool, &args);
    let found = json!({ "category": "materials/metals", "query": "gold polished" });
    let found = said(&run("library_search", found).unwrap());
    assert_eq!(found["items"][0]["item"], "materials/gold-polished", "{found}");
    let e = run("library_add", json!({ "item": "materials/gold-polished" })).unwrap_err();
    assert!(e.fix.contains("material_put") && e.fix.contains("gold-polished"), "{e:?}");
    assert!(add_to_place(&d.0, &Library::open(None, None), "materials/gold-polished").is_err());
    assert!(!d.0.join("assets").exists() && !d.0.join("docs").exists(), "nothing was written");
}
