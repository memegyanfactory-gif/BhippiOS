//! The node-graph tools (engine plan §10.1a N6, G3.31): `graph_run` edits a
//! `*.graph.json` with a list of `graph_*` commands, `graph_inspect` reports
//! what it makes, in numbers and as a picture. They need no game: any folder
//! can hold graphs.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bhippi_engine::world::EngineError;
use bhippi_graph::recipes::{TerrainSource, ground, terrain};
use bhippi_graph::value::CHANNELS;
use bhippi_graph::{
    Evaluator, Graph, GraphCommand, GraphError, Value as Flow, apply_all, file, preview,
};
use bhippi_mcp::rpc::{ToolOutput, tool_def as tool};
use serde_json::{Value, json};

use crate::agent::{inside, need, need_str, ok};

/// The starting graphs `graph_run` offers.
const RECIPES: [&str; 3] = ["ground", "terrain", "terrain-image"];
/// Size of the pictures `graph_inspect` returns.
const PICTURE: (u32, u32) = (640, 480);

/// The last graph looked at, with its kept results: the next edit of the
/// same file recomputes only what it touched. One only, to bound memory.
#[derive(Default)]
pub(crate) struct GraphTools {
    last: Mutex<Option<(PathBuf, Evaluator)>>,
}

pub(crate) fn definitions() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    vec![
        tool(
            "graph_run",
            "Edits a node graph (meshes, scatter, textures, materials, terrain as nodes) with a list of graph_* commands: all apply or none. Makes the file if missing. Read engine_docs `graphs` and `nodes` first.",
            json!({
                "file": s("graphs/ground.graph.json"),
                "commands": { "type": "array", "items": { "type": "object" }, "description": "[{ op: graph_add_node, kind, id }, …]" },
                "recipe": s("Start a new file from: ground, terrain, terrain-image"),
                "dry_run": { "type": "boolean", "description": "Report the changes, write nothing" }
            }),
            &["file"],
        ),
        tool(
            "graph_inspect",
            "Computes a node graph, or one node of it, and returns its nodes, counts, size and a picture.",
            json!({ "file": s("The graph file"), "node": s("A node id; default the output") }),
            &["file"],
        ),
    ]
}

/// A graph error with the file it is about.
fn named(file: &str, e: GraphError) -> EngineError {
    EngineError::new(e.code, format!("{file}: {}", e.location), e.message)
        .suggest(e.did_you_mean)
        .fix(e.fix)
}

impl GraphTools {
    pub(crate) fn call(
        &self,
        root: &Path,
        name: &str,
        args: &Value,
    ) -> Result<ToolOutput, EngineError> {
        let shown = need_str(args, "file")?;
        let path = inside(root, shown)?;
        if !file::is_graph_file(&path) {
            return Err(EngineError::new("bad_name", shown, "A graph's file ends in .graph.json.")
                .fix("Use a name like graphs/ground.graph.json."));
        }
        if name == "graph_run" {
            self.run(shown, &path, args)
        } else {
            self.inspect(shown, &path, args)
        }
    }

    /// Runs `f` with the evaluator kept for this file.
    fn with_evaluator<T>(&self, path: &Path, f: impl FnOnce(&mut Evaluator) -> T) -> T {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let mut ev = match last.take() {
            Some((p, ev)) if p == path => ev,
            _ => Evaluator::new(),
        };
        ev.base_dir = Some(file::base_dir_for(path));
        let out = f(&mut ev);
        // With little memory left nothing is kept for later.
        *last = (!bhippi_governor::memory_short()).then(|| (path.to_path_buf(), ev));
        out
    }

    fn run(&self, shown: &str, path: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let recipe = args.get("recipe").and_then(Value::as_str);
        let mut graph = match (path.exists(), recipe) {
            (true, Some(_)) => {
                return Err(EngineError::new("file_exists", shown, "A recipe starts a new file.")
                    .fix("Name a file that does not exist yet, or leave `recipe` out to edit this one."));
            }
            (true, None) => file::load(path).map_err(|e| named(shown, e))?,
            (false, None) => Graph::new(),
            (false, Some("ground")) => ground(),
            (false, Some("terrain")) => terrain(TerrainSource::Noise { seed: 1 }),
            (false, Some("terrain-image")) => {
                terrain(TerrainSource::Image { path: "assets/textures/heights.png" })
            }
            (false, Some(other)) => {
                return Err(EngineError::new(
                    "unknown_recipe",
                    "recipe",
                    format!("No recipe `{other}`."),
                )
                .suggest(bhippi_engine::world::did_you_mean(other, RECIPES))
                .fix(format!("Use one of: {}.", RECIPES.join(", "))));
            }
        };
        let list = match args.get("commands") {
            None if recipe.is_some() => &[][..],
            _ => need(args, "commands")?.as_array().map(Vec::as_slice).ok_or_else(|| {
                EngineError::new("bad_argument", "commands", "`commands` must be a list.")
            })?,
        };
        let commands: Vec<GraphCommand> = list
            .iter()
            .enumerate()
            .map(|(k, c)| {
                GraphCommand::from_json(&c.to_string()).map_err(|mut e| {
                    e.location = format!("command {}: {}", k + 1, e.location);
                    named(shown, e)
                })
            })
            .collect::<Result<_, _>>()?;
        let changes = apply_all(&mut graph, &commands).map_err(|e| named(shown, e))?;
        let added: Vec<_> = changes.iter().flat_map(|c| &c.added_nodes).collect();
        // Nodes given no position get a tidy one for the user's node editor.
        let unplaced: Vec<String> = commands
            .iter()
            .zip(&changes)
            .filter(|(c, _)| matches!(c, GraphCommand::AddNode { pos: None, .. }))
            .flat_map(|(_, ch)| ch.added_nodes.clone())
            .filter(|id| graph.node(id).is_some())
            .collect();
        bhippi_graph::layout::place_new(&mut graph, &unplaced);
        let removed: Vec<_> = changes.iter().flat_map(|c| &c.removed_nodes).collect();
        let changed: Vec<_> = changes.iter().flat_map(|c| &c.changed_params).collect();
        let unlinked: Vec<_> = changes
            .iter()
            .flat_map(|c| &c.removed_links)
            .map(|l| format!("{} -> {}", l.from, l.to))
            .collect();
        let dry = args.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
        if !dry {
            file::save(path, &graph).map_err(|e| named(shown, e))?;
        }
        let mut report = json!({
            "file": shown, "written": !dry, "nodes": graph.nodes.len(), "links": graph.links.len(),
            "added": added, "removed": removed, "changed": changed, "links_removed": unlinked,
        });
        if graph.output.is_empty() {
            report["next"] = json!("Add an `output` node and link the result to it.");
        } else if !dry {
            // A value that cannot be computed is said now, not at the next look.
            match self.with_evaluator(path, |ev| ev.evaluate(&graph)) {
                Ok(_) => report["next"] = json!("Look at it with graph_inspect."),
                Err(e) => {
                    report["problem"] = serde_json::to_value(named(shown, e)).unwrap_or_default()
                }
            }
        }
        Ok(ok(report))
    }

    fn inspect(&self, shown: &str, path: &Path, args: &Value) -> Result<ToolOutput, EngineError> {
        let graph = file::load(path).map_err(|e| named(shown, e))?;
        let node = args.get("node").and_then(Value::as_str);
        let (outputs, picture, stats) = self
            .with_evaluator(path, |ev| -> Result<_, GraphError> {
                let mut outputs = serde_json::Map::new();
                let picture = match node {
                    None => {
                        let out = ev.evaluate(&graph)?;
                        outputs.insert(
                            "geometry".into(),
                            describe(&Flow::Geometry(out.geometry.clone())),
                        );
                        if let Some(m) = &out.material {
                            outputs.insert("material".into(), describe(&Flow::Material(m.clone())));
                        }
                        Some(preview::render(&out, PICTURE.0, PICTURE.1, 50.0))
                    }
                    Some(id) => {
                        let values = ev.evaluate_node(&graph, id)?;
                        let spec = graph.node(id).and_then(|n| bhippi_graph::spec(&n.kind));
                        for (o, v) in spec.iter().flat_map(|s| &s.outputs).zip(values.iter()) {
                            outputs.insert(o.name.into(), describe(v));
                        }
                        values.iter().find_map(|v| preview::of_value(v, PICTURE.0, PICTURE.1))
                    }
                };
                Ok((outputs, picture, ev.stats.clone()))
            })
            .map_err(|e| named(shown, e))?;
        let nodes: Vec<String> =
            graph.nodes.iter().map(|n| format!("{} ({})", n.id, n.kind)).collect();
        let exposed: Vec<Value> = graph
            .exposed
            .iter()
            .map(|e| json!({ "name": e.name, "input": format!("{}.{}", e.node, e.input) }))
            .collect();
        let mut out = ok(json!({
            "file": shown, "nodes": nodes, "output": graph.output, "seed": graph.seed, "exposed": exposed,
            "result": outputs, "computed": stats.computed.len(), "reused": stats.reused.len(),
        }));
        if let Some(p) = picture {
            use base64::Engine as _;
            let png = p.png().map_err(|e| EngineError::new("write_failed", shown, e))?;
            let data = base64::engine::general_purpose::STANDARD.encode(png);
            out.content.push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
        }
        Ok(out)
    }
}

/// A result in numbers.
fn describe(v: &Flow) -> Value {
    let round = |x: f32| (x as f64 * 1000.0).round() / 1000.0;
    match v {
        Flow::Geometry(g) => {
            let (lo, hi) = g.bounds();
            let size: Vec<f64> = (0..3).map(|k| round(hi[k] - lo[k])).collect();
            json!({
                "vertices": g.points.len(), "faces": g.faces.len(),
                "triangles": g.faces.iter().map(|f| f.len().saturating_sub(2)).sum::<usize>(),
                "size_m": size, "lowest_m": round(lo[1]), "highest_m": round(hi[1]),
            })
        }
        Flow::Points(p) => json!({ "points": p.points.len() }),
        Flow::Texture(t) => {
            let (lo, hi) = t
                .pixels
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
            json!({ "width": t.width, "height": t.height, "lowest": round(lo), "highest": round(hi) })
        }
        Flow::Material(m) => CHANNELS
            .iter()
            .filter_map(|c| {
                let t = m.channel(c)?;
                let about = if t.pixels.len() == 1 {
                    json!(t.pixels[0].map(round))
                } else {
                    json!(format!("{} x {}", t.width, t.height))
                };
                Some((c.to_string(), about))
            })
            .collect::<serde_json::Map<_, _>>()
            .into(),
        v => v.to_json(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(o: &ToolOutput) -> Value {
        serde_json::from_str(o.content[0]["text"].as_str().unwrap()).unwrap()
    }

    /// The way an agent works: start from the recipe, look, change one
    /// thing, look again; then a wrong command, which changes nothing.
    #[test]
    fn an_agent_builds_edits_and_looks_at_a_graph() {
        let root = std::env::temp_dir().join(format!("bhippi-graph-tools-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let t = GraphTools::default();
        let file = "graphs/ground.graph.json";
        let made = said(
            &t.call(&root, "graph_run", &json!({ "file": file, "recipe": "ground" })).unwrap(),
        );
        assert_eq!(made["written"], true);
        assert!(made.get("problem").is_none(), "{made}");
        let seen = t.call(&root, "graph_inspect", &json!({ "file": file })).unwrap();
        assert_eq!(seen.content[1]["type"], "image");
        let first = said(&seen);
        assert!(first["result"]["geometry"]["vertices"].as_u64().unwrap() > 4000, "{first}");
        assert_eq!(first["computed"], 0, "graph_run already computed it");
        let denser = json!([{ "op": "graph_set_param", "node": "small_points", "input": "density", "value": 8 }]);
        let dry = json!({ "file": file, "commands": denser, "dry_run": true });
        let before = std::fs::read_to_string(root.join(file)).unwrap();
        assert_eq!(
            said(&t.call(&root, "graph_run", &dry).unwrap())["changed"][0],
            "small_points.density"
        );
        assert_eq!(
            std::fs::read_to_string(root.join(file)).unwrap(),
            before,
            "a dry run writes nothing"
        );
        t.call(&root, "graph_run", &json!({ "file": file, "commands": denser })).unwrap();
        let second = said(&t.call(&root, "graph_inspect", &json!({ "file": file })).unwrap());
        assert!(
            second["result"]["geometry"]["vertices"].as_u64()
                > first["result"]["geometry"]["vertices"].as_u64()
        );
        let one =
            t.call(&root, "graph_inspect", &json!({ "file": file, "node": "bumps" })).unwrap();
        assert_eq!(said(&one)["result"]["texture"]["width"], 128);
        assert_eq!(one.content[1]["type"], "image", "a texture is shown as a picture");
        let before = std::fs::read_to_string(root.join(file)).unwrap();
        let wrong = json!([
            { "op": "graph_set_param", "node": "relief", "input": "strength", "value": 1 },
            { "op": "graph_connect", "from": "bumps.texture", "to": "relief.hieght" }
        ]);
        let e =
            t.call(&root, "graph_run", &json!({ "file": file, "commands": wrong })).err().unwrap();
        assert_eq!((e.code.as_str(), e.did_you_mean[0].as_str()), ("unknown_socket", "height"));
        assert!(e.location.contains("command 2"), "{e}");
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), before);
        for (args, code) in [
            (json!({ "file": "../out.graph.json", "recipe": "ground" }), "bad_path"),
            (json!({ "file": "graphs/a.json", "recipe": "ground" }), "bad_name"),
            (json!({ "file": file, "recipe": "ground" }), "file_exists"),
            (json!({ "file": "graphs/b.graph.json", "recipe": "grund" }), "unknown_recipe"),
            (json!({ "file": "graphs/b.graph.json" }), "missing_argument"),
        ] {
            assert_eq!(t.call(&root, "graph_run", &args).err().unwrap().code, code, "{args}");
        }
        // A missing height map is said at once, and the file is still there to fix.
        let image = json!({ "file": "graphs/land.graph.json", "recipe": "terrain-image" });
        let r = said(&t.call(&root, "graph_run", &image).unwrap());
        assert_eq!(r["problem"]["code"], "node_failed", "{r}");
        let _ = std::fs::remove_dir_all(root);
    }
}
