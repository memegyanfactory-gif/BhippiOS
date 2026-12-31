//! All that lies in the program is good: every surface compiles, every
//! material can be shown, and what a renderer is told is what the page tells
//! its own shader.

use bhippi_material::{
    Library, Material, Onto, check::check, material::LAYERS, measured, photo, told,
};
use serde_json::{Value, json};

fn page() -> Value {
    serde_json::from_str(include_str!("page.json")).unwrap()
}

/// Whether two rows of numbers say the same, and where they do not.
#[track_caller]
fn same(what: &str, ours: impl IntoIterator<Item = f32>, theirs: &Value) {
    let ours: Vec<f32> = ours.into_iter().collect();
    let theirs: Vec<f32> =
        theirs.as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect();
    assert_eq!(ours.len(), theirs.len(), "{what}");
    for (i, (a, b)) in ours.iter().zip(&theirs).enumerate() {
        assert!(
            (a - b).abs() <= 2e-6 * b.abs().max(1.0),
            "{what}: number {i} is {a}, the page's {b}"
        );
    }
}

#[test]
fn every_surface_compiles() {
    let library = Library::built_in();
    assert_eq!(library.refused, Vec::<String>::new());
    assert!(library.surfaces.len() > 100, "{}", library.surfaces.len());
    let mut bad = Vec::new();
    let sources = library.surfaces.keys().map(|id| (id.as_str(), library.paint(id).unwrap()));
    for (id, source) in sources.chain([("noise", library.noise())]) {
        let read = naga::front::glsl::Frontend::default()
            .parse(&naga::ShaderStage::Fragment.into(), &source)
            .map_err(|e| e.emit_to_string(&source));
        let checked = read.and_then(|module| {
            let all = naga::valid::ValidationFlags::all();
            naga::valid::Validator::new(all, naga::valid::Capabilities::default())
                .validate(&module)
                .map_err(|e| e.emit_to_string(&source))
        });
        if let Err(e) = checked {
            bad.push(format!("{id}: {}", e.chars().take(600).collect::<String>()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn every_material_is_good_and_makes_its_table() {
    let library = Library::built_in();
    assert!(library.materials.len() > 400, "{}", library.materials.len());
    let (mut bad, mut photographs) = (Vec::new(), 0);
    for (id, m) in &library.materials {
        bad.extend(check(library, m).into_iter().map(|e| format!("{id}: {e}")));
        let t = told(library, m, Onto::Any);
        assert!(!t.own, "{id}: nothing is known of a model's map");
        let shown = m.layers.iter().filter(|l| !l.off).count();
        assert_eq!(t.tiles.len(), shown.min(LAYERS), "{id}");
        assert!(t.table.iter().flatten().all(|x| x.is_finite()), "{id}");
        assert!(t.tiles.iter().all(|t| t.size > 0.0 && t.own > 0.0), "{id}");
        for name in library.photographs(m) {
            photographs += 1;
            let whole = |p: bhippi_material::Photo| p.iter().all(|p| p.starts_with(b"\xff\xd8"));
            assert_eq!(photo(name).map(whole), cfg!(feature = "pictures").then_some(true), "{id}");
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(photographs > 0, "no material starts from a photograph");
}

/// The table of `Look.told()` and what `Painter.told()` paints from, number
/// for number, of materials that use every kind of word.
#[test]
fn the_table_is_the_pages() {
    let page = page();
    let mut library = Library::default();
    for (id, text) in page["surfaces"].as_object().unwrap() {
        let s = bhippi_material::Surface::read(id, text.as_str().unwrap(), |_| None).unwrap();
        library.surfaces.insert(id.clone(), s);
    }
    for m in page["materials"].as_array().unwrap() {
        let id = m["id"].as_str().unwrap();
        let spec = Material::read(id, &m["spec"].to_string()).unwrap();
        let on = [(Onto::Any, "any"), (Onto::Shape, "shape"), (Onto::Mapped, "mapped")];
        for (on, theirs) in on.map(|(on, name)| (on, &m["on"][name])) {
            let t = told(&library, &spec, on);
            same(id, t.table.into_iter().flatten(), &theirs["table"]);
            assert_eq!(t.glass.is_some(), !theirs["glass"].is_null(), "{id}");
            if let Some(g) = t.glass {
                same(&format!("{id}, glass"), g.into_iter().flatten(), &theirs["glass"]);
            }
            for (i, (tile, theirs)) in
                t.tiles.iter().zip(m["tiles"].as_array().unwrap()).enumerate()
            {
                let what = format!("{id}, tile {i}");
                same(&what, tile.set, &theirs["set"]);
                same(&what, tile.colors.iter().flat_map(|c| [c[0], c[1], c[2]]), &theirs["colors"]);
                same(&what, [tile.size, tile.deep], &json!([theirs["size"], theirs["deep"]]));
            }
        }
    }
}

#[test]
fn metals_have_the_pages_colours() {
    let page = page();
    let theirs = page["metals"].as_object().unwrap();
    assert_eq!(measured::metals().len(), theirs.len());
    for (key, m) in measured::metals() {
        let both = m.f0.into_iter().chain(m.f82).map(|x| x as f32);
        let all: Vec<Value> = theirs[key]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c.as_array().unwrap().clone())
            .collect();
        same(key, both, &json!(all));
    }
}

fn thing(library: &Library) -> Material {
    let text = json!({ "version": 2, "name": "Tin", "kind": "metals", "about": "A test.", "layers": [
        { "surface": "metal_plain", "metal": "copper" },
        { "surface": "rust", "set": { "spread": 0.2 }, "mask": { "amount": 0.4 } },
    ]});
    let m = Material::read("tin", &text.to_string()).unwrap();
    assert_eq!(check(library, &m), Vec::<String>::new());
    m
}

#[test]
fn a_material_is_changed_by_name() {
    let library = Library::built_in();
    let mut m = thing(library);
    let mut set = |path: &str, value: Value| m.set(library, path, &value).map(|()| m.clone());
    assert_eq!(set("rust.spread", json!(0.4)).unwrap().layers[1].set["spread"], 0.4);
    // The only layer that has the word need not be named.
    assert_eq!(set("powder", json!(0.7)).unwrap().layers[1].set["powder"], 0.7);
    assert_eq!(set("rust.main", json!("#102030")).unwrap().layers[1].colors.len(), 1);
    assert_eq!(set("rust.mask.edges", json!(0.5)).unwrap().layers[1].mask.edges, Some(0.5));
    assert_eq!(set("rust.hollows", json!(0.6)).unwrap().layers[1].mask.hollows, Some(0.6));
    // One that every layer has is the base's.
    assert_eq!(set("coat", json!(1)).unwrap().layers[0].look.coat, Some(1.0));
    assert_eq!(
        set("metal_plain.metal", json!("gold")).unwrap().layers[0].metal.as_deref(),
        Some("gold")
    );
    assert!(set("rust.on", json!(false)).unwrap().layers[1].off);
    assert!(!set("rust", json!(true)).unwrap().layers[1].off);
    // Taken back.
    assert!(!set("rust.spread", Value::Null).unwrap().layers[1].set.contains_key("spread"));
    // Whole layers.
    let two = set("dust", json!({ "mask": { "up": 0.6 }, "size": 2 })).unwrap();
    assert_eq!((two.layers.len(), two.layers[2].size), (3, Some(2.0)));
    let two = set("dust-2", json!({ "mask": { "hollows": 1 }, "place": 2 })).unwrap();
    assert_eq!(two.names(), ["metal_plain", "dust", "rust", "dust-2"]);
    let two = set("dust-2.place", json!(2)).unwrap();
    assert_eq!(two.layers[1].mask.up, Some(0.6));
    let two = set("dust", Value::Null).unwrap();
    assert_eq!(two.names(), ["metal_plain", "dust", "rust"]);
    // What cannot be says why, and changes nothing.
    let before = m.clone();
    for (path, value, why) in [
        ("rust.spred", json!(0.4), "did you mean spread"),
        ("rust.spread", json!(7), "goes from 0 to 1"),
        ("rust.spread", json!("much"), "spread"),
        ("rust.main", json!("reddish"), "is no colour like"),
        ("rust.look.ior", json!(0.2), "goes from 1 to 4.5"),
        ("moss.size", json!(1), "its layers are metal_plain, dust, rust"),
        ("metal_plain.metal", json!("cooper"), "did you mean copper"),
        ("rusty", json!({}), "did you mean rust"),
        ("nothing", json!(1), "no such layer or word"),
    ] {
        let e = m.set(library, path, &value).unwrap_err();
        assert!(e.contains(why), "{path}: {e}");
        assert_eq!(m, before);
    }
}

/// In whatever order a map gives them.
#[test]
fn many_changes_at_once_do_not_get_in_each_others_way() {
    let library = Library::built_in();
    let set = json!({
        "dust.color": null, "dust.place": 1, "dust": { "mask": { "up": 0.5 } }, "rust": null,
        "rust.spread": 0.9, "dust.vary": 0.3,
    });
    let mut set = set.as_object().unwrap().clone();
    set.remove("dust.color");
    let m = thing(library).changed(library, &set).unwrap();
    assert_eq!(m.names(), ["dust", "metal_plain"]);
    assert_eq!(m.layers[0].vary, Some(0.3));
    let none = json!({ "rust": null, "metal_plain": null });
    let e = thing(library).changed(library, none.as_object().unwrap()).unwrap_err();
    assert!(e.contains("nothing would be left"), "{e}");
}

/// A file that is written again says the same.
#[test]
fn a_material_survives_being_written() {
    let library = Library::built_in();
    for (id, m) in &library.materials {
        let text = serde_json::to_string(m).unwrap();
        assert_eq!(&Material::read(id, &text).unwrap(), m, "{id}");
    }
}

#[test]
fn a_material_is_found_by_words() {
    let library = Library::built_in();
    let ids = |words, kind| -> Vec<&str> {
        library.find(words, kind).iter().map(|m| m.id.as_str()).collect()
    };
    assert!(ids("brushed steel", "").contains(&"steel-brushed"));
    assert!(ids("polished", "metals").contains(&"gold-polished"));
    assert!(ids("bricks", "")[0].contains("brick"));
    assert!(ids("", "gems").len() > 10);
    assert!(ids("nothing-like-this", "").is_empty());
    assert_eq!(library.kinds().values().sum::<usize>(), library.materials.len());
    let e = library.material("steel-brushd").unwrap_err();
    assert!(e.contains("steel-brushed"), "{e}");
}
