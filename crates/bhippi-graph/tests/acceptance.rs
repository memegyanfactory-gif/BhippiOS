//! Acceptance tests C28, C29 and C30 of `docs/engine/g3-acceptance.md`, and
//! the node side of C14 (the layer stack is a node chain).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use bhippi_graph::recipes::{TerrainSource, ground, terrain};
use bhippi_graph::value::CHANNELS;
use bhippi_graph::{
    Evaluator, Graph, GraphCommand, GraphError, LayerSpec, Value, apply_all, docs_markdown,
    preview, read_stack, restack, specs,
};
use serde_json::json;

fn run(g: &mut Graph, text: &str) -> Result<(), GraphError> {
    GraphCommand::from_json(text)?.apply(g).map(|_| ())
}

/// Runs a JSON list of commands as one edit.
fn run_all(g: &mut Graph, cmds: serde_json::Value) -> Result<(), GraphError> {
    let cmds: Vec<GraphCommand> = serde_json::from_value(cmds).unwrap();
    apply_all(g, &cmds).map(|_| ())
}

fn set(g: &mut Graph, node: &str, input: &str, value: serde_json::Value) {
    GraphCommand::SetParam { node: node.into(), input: input.into(), value }.apply(g).unwrap();
}

/// `node` and every node that (through any links) takes something from it.
fn downstream(g: &Graph, node: &str) -> BTreeSet<String> {
    g.nodes
        .iter()
        .filter(|n| g.upstream_order(&n.id).iter().any(|u| u == node))
        .map(|n| n.id.clone())
        .collect()
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bhippi-graph-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ----- C28: graphs -----

#[test]
fn c28_wrong_graphs_are_refused_with_the_name_that_was_meant() {
    let mut g = Graph::new();
    run(&mut g, r#"{"op":"graph_add_node","kind":"plane","id":"ground"}"#).unwrap();
    run(&mut g, r#"{"op":"graph_add_node","kind":"noise","id":"bumps"}"#).unwrap();
    run(&mut g, r#"{"op":"graph_add_node","kind":"displace","id":"relief"}"#).unwrap();
    let before = g.clone();
    let cases = [
        (json!({"op":"graph_add_node","kind":"vornoi"}), "unknown_node_type", "voronoi"),
        (json!({"op":"graph_ad_node","kind":"noise"}), "unknown_command", "graph_add_node"),
        (
            json!({"op":"graph_connect","from":"bump.texture","to":"relief.height"}),
            "unknown_node",
            "bumps",
        ),
        (
            json!({"op":"graph_connect","from":"bumps.textur","to":"relief.height"}),
            "unknown_socket",
            "texture",
        ),
        (
            json!({"op":"graph_set_param","node":"relief","input":"strenght","value":1}),
            "unknown_parameter",
            "strength",
        ),
        (
            json!({"op":"graph_set_param","node":"relief","input":"direction","value":"upp"}),
            "unknown_choice",
            "up",
        ),
        (
            json!({"op":"graph_connect","from":"bumps.texture","to":"relief.geometry"}),
            "type_mismatch",
            "",
        ),
        (
            json!({"op":"graph_set_param","node":"bumps","input":"octaves","value":99}),
            "out_of_range",
            "",
        ),
        (
            json!({"op":"graph_set_param","node":"bumps","input":"octaves","value":"four"}),
            "wrong_type",
            "",
        ),
        (json!({"op":"graph_add_node","kind":"noise","id":"a b"}), "bad_node_id", ""),
        (json!({"op":"graph_add_node","kind":"noise","id":"bumps"}), "duplicate_node", ""),
        (json!({"op":"graph_add_node","kind":"noise","position":[1,2]}), "bad_command_json", ""),
    ];
    for (cmd, code, meant) in cases {
        let e = run(&mut g, &cmd.to_string()).expect_err(&cmd.to_string());
        assert_eq!(e.code, code, "{cmd}: {e}");
        if !meant.is_empty() {
            assert_eq!(e.did_you_mean.first().map(String::as_str), Some(meant), "{cmd}: {e}");
        }
        assert_eq!(g, before, "a refused command changes nothing: {cmd}");
    }
}

#[test]
fn c28_a_loop_is_refused_and_named() {
    let mut g = Graph::new();
    run_all(
        &mut g,
        json!([
            {"op":"graph_add_node","kind":"invert","id":"a"},
            {"op":"graph_add_node","kind":"invert","id":"b"},
            {"op":"graph_add_node","kind":"invert","id":"c"},
            {"op":"graph_connect","from":"a.texture","to":"b.texture"},
            {"op":"graph_connect","from":"b.texture","to":"c.texture"}
        ]),
    )
    .unwrap();
    let e =
        run(&mut g, r#"{"op":"graph_connect","from":"c.texture","to":"a.texture"}"#).unwrap_err();
    assert_eq!(e.code, "cycle");
    for id in ["a", "b", "c"] {
        assert!(e.message.contains(id), "{e}");
    }
    // The same loop written into the file by hand is refused when read.
    let text = g.to_json().replace(
        "\"links\": [",
        "\"links\": [ { \"from\": \"c.texture\", \"to\": \"a.texture\" },",
    );
    assert_eq!(Graph::from_json(&text).unwrap_err().code, "cycle");
    // So are a misspelt type and an unknown field, with the place.
    let wrong = g.to_json().replacen("\"invert\"", "\"inverd\"", 1);
    let e = Graph::from_json(&wrong).unwrap_err();
    assert_eq!((e.code, e.did_you_mean[0].as_str()), ("unknown_node_type", "invert"));
    let wrong = g.to_json().replacen("\"kind\"", "\"type\"", 1);
    assert!(Graph::from_json(&wrong).unwrap_err().message.contains("type"));
}

#[test]
fn c28_only_what_lies_downstream_of_an_edit_is_computed_again() {
    let mut g = ground();
    let mut ev = Evaluator::new();
    ev.evaluate(&g).unwrap();
    let all = ev.stats.computed.len();
    assert_eq!(all, g.nodes.len(), "every node of the recipe takes part");
    ev.evaluate(&g).unwrap();
    assert!(ev.stats.computed.is_empty(), "nothing changed, nothing computed");
    assert_eq!(ev.stats.reused.len(), all);
    for (node, input, value) in [
        ("sand", "roughness", json!(0.8)),
        ("big_points", "density", json!(0.1)),
        ("stone_noise", "seed", json!(8)),
        ("bumps", "scale", json!(5.0)),
        ("ground", "size", json!(12.0)),
    ] {
        set(&mut g, node, input, value);
        ev.evaluate(&g).unwrap();
        let computed: BTreeSet<String> = ev.stats.computed.iter().cloned().collect();
        assert_eq!(computed, downstream(&g, node), "after editing {node}.{input}");
        assert_eq!(computed.len() + ev.stats.reused.len(), all);
    }
    // Moving a node in the editor is not a change of the result.
    GraphCommand::MoveNode { node: "bumps".into(), pos: [9.0, 9.0] }.apply(&mut g).unwrap();
    ev.evaluate(&g).unwrap();
    assert!(ev.stats.computed.is_empty());
}

#[test]
fn c28_the_same_graph_and_seed_give_the_same_bytes() {
    let g = ground();
    let a = Evaluator::new().evaluate(&g).unwrap().to_bytes();
    let b = Evaluator::new().evaluate(&Graph::from_json(&g.to_json()).unwrap()).unwrap();
    assert!(a == b.to_bytes(), "two fresh evaluations, the second from the saved file");
    let mut other = g.clone();
    GraphCommand::SetSeed { seed: 1 }.apply(&mut other).unwrap();
    assert!(Evaluator::new().evaluate(&other).unwrap().to_bytes() != a, "another seed differs");
}

#[test]
fn graphs_round_trip_as_text_and_dry_run_changes_nothing() {
    let mut g = ground();
    run(
        &mut g,
        r#"{"op":"graph_expose_param","node":"relief","input":"strength","name":"bumpiness"}"#,
    )
    .unwrap();
    g.set_exposed("bumpiness", json!(0.9)).unwrap();
    assert_eq!(g.node("relief").unwrap().params["strength"], json!(0.9));
    assert_eq!(g.set_exposed("bumpines", json!(1)).unwrap_err().did_you_mean, ["bumpiness"]);
    let text = g.to_json();
    let back = Graph::from_json(&text).unwrap();
    assert_eq!(back, g);
    assert_eq!(back.to_json(), text);
    let before = g.clone();
    let cmd = GraphCommand::RemoveNode { node: "relief".into() };
    let would = cmd.dry_run(&g).unwrap();
    assert_eq!(g, before);
    assert_eq!(would, cmd.apply(&mut g).unwrap());
    assert_eq!(would.removed_nodes, ["relief"]);
    assert_eq!(would.removed_links.len(), 5);
    assert!(g.exposed.is_empty(), "its exposed value goes with it");
}

#[test]
fn a_list_of_commands_applies_whole_or_not_at_all() {
    let mut g = Graph::new();
    let e = run_all(
        &mut g,
        json!([
            { "op": "graph_add_node", "kind": "plane" },
            { "op": "graph_connect", "from": "plane.geometry", "to": "nowhere.geometry" }
        ]),
    )
    .unwrap_err();
    assert!(e.location.starts_with("command 2"), "{e}");
    assert!(g.nodes.is_empty());
}

#[test]
fn every_node_type_computes_on_its_defaults_and_is_documented() {
    let docs = docs_markdown();
    for s in specs() {
        assert!(docs.contains(&format!("### `{}`", s.kind)));
        let mut g = Graph::new();
        run_all(&mut g, json!([{ "op": "graph_add_node", "kind": s.kind, "id": "n" }])).unwrap();
        let got = Evaluator::new().evaluate_node(&g, "n");
        if s.kind == "image" {
            assert_eq!(got.unwrap_err().code, "node_failed", "no file named");
            continue;
        }
        let got = got.unwrap_or_else(|e| panic!("{}: {e}", s.kind));
        let types: Vec<_> = got.iter().map(Value::socket_type).collect();
        let want: Vec<_> = s.outputs.iter().map(|o| Some(o.ty)).collect();
        assert_eq!(types, want, "{} gives what it says", s.kind);
        for i in &s.inputs {
            assert!(!i.doc.is_empty(), "{}.{} is documented", s.kind, i.name);
        }
    }
}

#[test]
fn too_many_copies_are_refused_before_memory_runs_out() {
    let mut g = Graph::new();
    run_all(
        &mut g,
        json!([
            {"op":"graph_add_node","kind":"plane"},
            {"op":"graph_add_node","kind":"scatter"},
            {"op":"graph_add_node","kind":"uv_sphere"},
            {"op":"graph_add_node","kind":"instance"},
            {"op":"graph_set_param","node":"plane","input":"size","value":100},
            {"op":"graph_set_param","node":"scatter","input":"density","value":1000},
            {"op":"graph_set_param","node":"uv_sphere","input":"segments","value":64},
            {"op":"graph_set_param","node":"uv_sphere","input":"rings","value":32},
            {"op":"graph_connect","from":"plane.geometry","to":"scatter.geometry"},
            {"op":"graph_connect","from":"scatter.points","to":"instance.points"},
            {"op":"graph_connect","from":"uv_sphere.geometry","to":"instance.instance"}
        ]),
    )
    .unwrap();
    let e = Evaluator::new().evaluate_node(&g, "instance").unwrap_err();
    assert_eq!(e.code, "node_failed");
    assert!(e.location.contains("instance") && e.message.contains("limit"), "{e}");
}

// ----- C14 (node side): layers are nodes -----

#[test]
fn c14_the_layer_stack_and_the_node_chain_are_the_same_file() {
    let mut g = ground();
    let (base, layers) = read_stack(&g, "out").unwrap();
    assert_eq!(base.as_deref(), Some("soil.material"));
    let names: Vec<_> = layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["gravel", "path"], "bottom first");
    // Writing the stack back unchanged leaves the same result.
    let first = Evaluator::new().evaluate(&g).unwrap().to_bytes();
    let cmds = restack(&g, base.as_deref(), &layers, "out");
    apply_all(&mut g, &cmds).unwrap();
    assert_eq!(read_stack(&g, "out").unwrap().1, layers);
    assert!(Evaluator::new().evaluate(&g).unwrap().to_bytes() == first);
    // Reordered, one layer added, then all but one removed: both views agree.
    let moss = LayerSpec {
        name: "moss".into(),
        fill: "sand.material".into(),
        mask: None,
        opacity: 0.25,
        mode: "multiply".into(),
        contrast: 8.0,
        channels: "base_color".into(),
    };
    let want = vec![layers[1].clone(), moss.clone(), layers[0].clone()];
    let cmds = restack(&g, base.as_deref(), &want, "out");
    apply_all(&mut g, &cmds).unwrap();
    assert_eq!(read_stack(&g, "out").unwrap(), (base.clone(), want));
    let cmds = restack(&g, base.as_deref(), std::slice::from_ref(&moss), "out");
    apply_all(&mut g, &cmds).unwrap();
    assert_eq!(read_stack(&g, "out").unwrap(), (base.clone(), vec![moss]));
    assert!(g.node("layer_path").is_none(), "a removed layer's node is gone");
    // No layers: the base goes straight to the output.
    let cmds = restack(&g, base.as_deref(), &[], "out");
    apply_all(&mut g, &cmds).unwrap();
    assert_eq!(g.link_into("out", "material").unwrap().from, "soil.material");
    Evaluator::new().evaluate(&g).unwrap();
}

#[test]
fn c14_a_layer_gives_the_documented_result_for_every_mode_and_channel() {
    // Flat materials: below 0.25, fill 0.5, opacity 0.5.
    let (a, b, k) = (0.25f32, 0.5f32, 0.5f32);
    let mixed = |m: f32| a + (m - a) * k;
    let modes = [
        ("mix", mixed(b)),
        ("multiply", mixed(a * b)),
        ("add", mixed(a + b)),
        ("subtract", mixed(a - b)),
        ("screen", mixed(1.0 - (1.0 - a) * (1.0 - b))),
        ("overlay", mixed(2.0 * a * b)),
        ("max", mixed(b)),
        ("min", mixed(a)),
        // Height: (0.5 - 0.25 + (2 x 0.5 - 1)) x contrast 1 + 0.5 = 0.75.
        ("height", a + (b - a) * 0.75),
    ];
    assert_eq!(modes.map(|m| m.0), bhippi_graph::nodes::material::LAYER_MODES);
    for (mode, want) in modes {
        for channel in CHANNELS {
            let mut g = Graph::new();
            let mut cmds = vec![
                json!({"op":"graph_add_node","kind":"material","id":"low"}),
                json!({"op":"graph_add_node","kind":"material","id":"high"}),
                json!({"op":"graph_add_node","kind":"layer","id":"top"}),
                json!({"op":"graph_connect","from":"low.material","to":"top.base"}),
                json!({"op":"graph_connect","from":"high.material","to":"top.fill"}),
            ];
            let mut value = |node: &str, input: &str, v: serde_json::Value| {
                cmds.push(json!({"op":"graph_set_param","node":node,"input":input,"value":v}))
            };
            for c in CHANNELS {
                value("low", c, json!(a));
                value("high", c, json!(b));
            }
            value("top", "mode", json!(mode));
            value("top", "channels", json!(channel));
            value("top", "opacity", json!(k));
            value("top", "contrast", json!(1.0));
            run_all(&mut g, json!(cmds)).unwrap();
            let out = Evaluator::new().evaluate_node(&g, "top").unwrap();
            let Value::Material(m) = &out[0] else { panic!("a material") };
            for c in CHANNELS {
                let got = m.channel(c).unwrap().value(0.5, 0.5);
                let want = if c == channel { want } else { a };
                assert!((got - want).abs() < 1e-6, "{mode} on {channel}: {c} is {got}, not {want}");
            }
        }
    }
}

// ----- C29: the ground recipe -----

/// Compares with the picture in `tests/golden` (made with
/// `BHIPPI_UPDATE_GOLDEN=1`, then looked at).
fn golden(name: &str, pic: &preview::Picture) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    if std::env::var_os("BHIPPI_UPDATE_GOLDEN").is_some() {
        pic.save_png(&path).unwrap();
    }
    let want = image::open(&path).unwrap().to_rgba8();
    assert_eq!(want.dimensions(), (pic.width, pic.height));
    // Other machines may round sines differently: a little room, no more.
    let off = want.as_raw().iter().zip(&pic.rgba).filter(|(a, b)| a.abs_diff(**b) > 8).count();
    let share = off as f64 / pic.rgba.len() as f64;
    if share >= 0.01 {
        let got = std::env::temp_dir().join(name);
        pic.save_png(&got).unwrap();
        panic!("{:.1} % of {name} differs; this run's picture: {}", share * 100.0, got.display());
    }
}

#[test]
fn c29_the_ground_recipe_builds_and_matches_its_golden_image() {
    let g = ground();
    let out = Evaluator::new().evaluate(&g).unwrap();
    let mesh = out.geometry.to_mesh().expect("the result is a mesh the kernel takes");
    assert!(mesh.validate().is_empty());
    assert!(out.material.is_some());
    golden("ground.png", &preview::render(&out, 480, 360, 50.0));
}

#[test]
fn c29_every_step_of_the_ground_can_be_edited_afterwards() {
    let original = ground();
    let mut ev = Evaluator::new();
    let first = ev.evaluate(&original).unwrap().to_bytes();
    // One edit per step of the recipe, in its order.
    for (step, node, input, value) in [
        ("plane", "ground", "size", json!(14.0)),
        ("subdivide", "detail", "levels", json!(2)),
        ("height map", "bumps", "octaves", json!(2)),
        ("displace", "relief", "strength", json!(1.2)),
        ("small stones", "small_points", "density", json!(1.0)),
        ("variation", "small_vary", "scale", json!(0.6)),
        ("big stones", "big_points", "scale_max", json!(0.8)),
        ("the path mask", "path", "width", json!(0.5)),
        ("the stone itself", "stone", "scale", json!([1.0, 1.0, 1.0])),
        ("soil colour", "soil_color", "high", json!([0.5, 0.3, 0.2, 1.0])),
        ("gravel", "gravel_mask", "low", json!(0.2)),
        ("path layer", "layer_path", "opacity", json!(0.3)),
    ] {
        let mut g = original.clone();
        set(&mut g, node, input, value);
        assert!(ev.evaluate(&g).unwrap().to_bytes() != first, "{step}: the result follows");
        // Nothing was destroyed: taking the edit back gives the first result.
        let old = original.node(node).unwrap().params.get(input).cloned();
        set(&mut g, node, input, old.unwrap_or(serde_json::Value::Null));
        assert!(ev.evaluate(&g).unwrap().to_bytes() == first, "{step}: undone");
    }
}

#[test]
fn c29_big_stones_keep_off_the_path_and_apart() {
    let g = ground();
    let mut ev = Evaluator::new();
    ev.evaluate(&g).unwrap();
    let Some(Value::Points(p)) = ev.output_value(&g, "big_points", "points") else { panic!() };
    assert!(p.points.len() >= 5, "{} big stones", p.points.len());
    for (k, a) in p.points.iter().enumerate() {
        // The path runs along X through the middle of the 10 m ground.
        assert!(a.position[2].abs() > 0.05, "a stone in the middle of the path");
        for b in &p.points[k + 1..] {
            let d = (0..3).map(|i| (a.position[i] - b.position[i]).powi(2)).sum::<f32>().sqrt();
            assert!(d >= 1.0, "two big stones {d} m apart");
        }
    }
}

// ----- C30: terrain -----

#[test]
fn c30_terrain_from_noise_is_the_same_for_the_same_seed() {
    let make = |seed| Evaluator::new().evaluate(&terrain(TerrainSource::Noise { seed })).unwrap();
    let out = make(5);
    assert!(out.to_bytes() == make(5).to_bytes());
    assert!(out.to_bytes() != make(6).to_bytes());
    golden("terrain.png", &preview::render(&out, 480, 360, 40.0));
}

#[test]
fn c30_terrain_from_an_image_has_the_heights_of_its_pixels() {
    let dir = temp("terrain");
    // A 16-bit ramp, finer than 8 bits can hold.
    let n = 65u32;
    let img = image::ImageBuffer::<image::Luma<u16>, _>::from_fn(n, n, |x, y| {
        image::Luma([(x * 700 + y * 13) as u16])
    });
    img.save(dir.join("heights.png")).unwrap();
    let g = terrain(TerrainSource::Image { path: "heights.png" });
    let mut ev = Evaluator::with_base_dir(&dir);
    ev.evaluate(&g).unwrap();
    let Some(Value::Geometry(land)) = ev.output_value(&g, "land", "geometry") else { panic!() };
    assert_eq!(land.points.len(), (n * n) as usize, "64 cells: one vertex per pixel");
    for (k, p) in land.points.iter().enumerate() {
        let (x, y) = (k as u32 % n, k as u32 / n);
        let want = (x * 700 + y * 13) as f32 / 65535.0 * 12.0;
        assert!((p[1] - want).abs() < 1e-3, "pixel {x},{y}: {} not {want}", p[1]);
    }
    // A changed file is read again; a missing one says which.
    image::ImageBuffer::<image::Luma<u16>, _>::from_pixel(n, n + 1, image::Luma([65535]))
        .save(dir.join("heights.png"))
        .unwrap();
    ev.evaluate(&g).unwrap();
    assert!(ev.stats.computed.contains(&"heights".to_string()));
    std::fs::remove_file(dir.join("heights.png")).unwrap();
    let e = ev.evaluate(&g).unwrap_err();
    assert!(e.message.contains("heights.png"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn c30_foliage_keeps_to_its_slope_and_height_masks() {
    let mut g = terrain(TerrainSource::Noise { seed: 5 });
    let mut ev = Evaluator::new();
    ev.evaluate(&g).unwrap();
    let points = |ev: &Evaluator, g: &Graph| {
        let Some(Value::Points(p)) = ev.output_value(g, "grass_points", "points") else { panic!() };
        p
    };
    let masked = points(&ev, &g);
    assert!(masked.points.len() > 100, "{}", masked.points.len());
    for p in &masked.points {
        let slope = p.normal[1].acos().to_degrees();
        assert!(slope <= 25.0 + 1e-3, "slope {slope}");
        assert!((1.5..=9.0).contains(&p.position[1]), "height {}", p.position[1]);
    }
    // Opening the masks adds plants and moves none of those there before.
    for (input, v) in [("slope_max", 180.0), ("height_min", -1000.0), ("height_max", 1000.0)] {
        set(&mut g, "grass_points", input, json!(v));
    }
    ev.evaluate(&g).unwrap();
    let open = points(&ev, &g);
    assert!(open.points.len() > masked.points.len());
    for p in &masked.points {
        assert!(open.points.contains(p));
    }
}
