//! Recipe graphs (engine plan §10.1a N1 and N8, tasks G3.25 and G3.34),
//! built only through `graph_*` commands, the same way an agent builds them.

use serde_json::json;

use crate::commands::{GraphCommand, apply_all};
use crate::graph::Graph;
use crate::layers::{LayerSpec, stack_commands};

fn add(kind: &str, id: &str) -> GraphCommand {
    GraphCommand::AddNode { kind: kind.into(), id: Some(id.into()), pos: None }
}
fn link(from: &str, to: &str) -> GraphCommand {
    GraphCommand::Connect { from: from.into(), to: to.into() }
}
fn set(node: &str, input: &str, value: serde_json::Value) -> GraphCommand {
    GraphCommand::SetParam { node: node.into(), input: input.into(), value }
}

/// The ground (G3.34): plane → subdivide → displace → small stones → big
/// stones (kept off the path) → blended texturing (soil, gravel by height
/// blend, a sandy path), all one graph.
pub fn ground() -> Graph {
    let mut g = Graph::new();
    let c = vec![
        // Base forms.
        add("plane", "ground"),
        set("ground", "size", json!(10.0)),
        set("ground", "subdivisions", json!(8)),
        add("subdivide", "detail"),
        set("detail", "levels", json!(3)),
        link("ground.geometry", "detail.geometry"),
        add("noise", "bumps"),
        set("bumps", "size", json!(128)),
        set("bumps", "scale", json!(3.0)),
        set("bumps", "octaves", json!(5)),
        set("bumps", "seed", json!(1)),
        add("displace", "relief"),
        set("relief", "strength", json!(0.6)),
        set("relief", "direction", json!("up")),
        link("detail.geometry", "relief.geometry"),
        link("bumps.texture", "relief.height"),
        // A stone.
        add("uv_sphere", "stone_shape"),
        set("stone_shape", "segments", json!(8)),
        set("stone_shape", "rings", json!(5)),
        add("noise", "stone_noise"),
        set("stone_noise", "size", json!(32)),
        set("stone_noise", "scale", json!(2.0)),
        set("stone_noise", "octaves", json!(2)),
        set("stone_noise", "seed", json!(7)),
        add("displace", "stone_lumps"),
        set("stone_lumps", "strength", json!(0.5)),
        link("stone_shape.geometry", "stone_lumps.geometry"),
        link("stone_noise.texture", "stone_lumps.height"),
        add("transform", "stone"),
        set("stone", "scale", json!([1.0, 0.55, 1.0])),
        link("stone_lumps.geometry", "stone.geometry"),
        // Small stones everywhere.
        add("scatter", "small_points"),
        set("small_points", "density", json!(4.0)),
        set("small_points", "seed", json!(2)),
        set("small_points", "scale_min", json!(0.04)),
        set("small_points", "scale_max", json!(0.1)),
        link("relief.geometry", "small_points.geometry"),
        add("randomize", "small_vary"),
        set("small_vary", "seed", json!(3)),
        link("small_points.points", "small_vary.points"),
        add("instance", "small_stones"),
        link("small_vary.points", "small_stones.points"),
        link("stone.geometry", "small_stones.instance"),
        // Big stones, kept off the path.
        add("gradient", "path"),
        set("path", "shape", json!("band")),
        set("path", "width", json!(0.25)),
        set("path", "size", json!(128)),
        add("invert", "off_path"),
        link("path.texture", "off_path.texture"),
        add("scatter", "big_points"),
        set("big_points", "density", json!(0.2)),
        set("big_points", "seed", json!(4)),
        set("big_points", "scale_min", json!(0.25)),
        set("big_points", "scale_max", json!(0.5)),
        set("big_points", "spacing", json!(1.0)),
        link("relief.geometry", "big_points.geometry"),
        link("off_path.texture", "big_points.mask"),
        add("instance", "big_stones"),
        link("big_points.points", "big_stones.points"),
        link("stone.geometry", "big_stones.instance"),
        add("merge", "all"),
        link("relief.geometry", "all.a"),
        link("small_stones.geometry", "all.b"),
        link("big_stones.geometry", "all.c"),
        // Materials.
        add("color_ramp", "soil_color"),
        set("soil_color", "low", json!([0.12, 0.08, 0.05, 1.0])),
        set("soil_color", "high", json!([0.32, 0.22, 0.13, 1.0])),
        link("bumps.texture", "soil_color.texture"),
        add("material", "soil"),
        set("soil", "roughness", json!(0.9)),
        link("soil_color.texture", "soil.base_color"),
        link("bumps.texture", "soil.height"),
        add("voronoi", "gravel_cells"),
        set("gravel_cells", "size", json!(128)),
        set("gravel_cells", "scale", json!(24.0)),
        set("gravel_cells", "seed", json!(5)),
        add("invert", "gravel_height"),
        link("gravel_cells.texture", "gravel_height.texture"),
        add("color_ramp", "gravel_color"),
        set("gravel_color", "low", json!([0.18, 0.18, 0.17, 1.0])),
        set("gravel_color", "high", json!([0.55, 0.53, 0.5, 1.0])),
        link("gravel_height.texture", "gravel_color.texture"),
        add("material", "gravel"),
        set("gravel", "roughness", json!(0.7)),
        link("gravel_color.texture", "gravel.base_color"),
        link("gravel_height.texture", "gravel.height"),
        add("noise", "gravel_spread"),
        set("gravel_spread", "size", json!(128)),
        set("gravel_spread", "scale", json!(4.0)),
        set("gravel_spread", "seed", json!(9)),
        add("mask", "gravel_mask"),
        set("gravel_mask", "low", json!(0.45)),
        set("gravel_mask", "high", json!(0.6)),
        link("gravel_spread.texture", "gravel_mask.texture"),
        add("material", "sand"),
        set("sand", "base_color", json!([0.62, 0.52, 0.36, 1.0])),
        set("sand", "roughness", json!(0.95)),
        add("output", "out"),
        link("all.geometry", "out.geometry"),
    ];
    apply_all(&mut g, &c).expect("the ground recipe is a valid graph");
    let stack = [
        LayerSpec {
            name: "gravel".into(),
            fill: "gravel.material".into(),
            mask: Some("gravel_mask.texture".into()),
            opacity: 1.0,
            mode: "height".into(),
            contrast: 8.0,
            channels: "all".into(),
        },
        LayerSpec {
            name: "path".into(),
            fill: "sand.material".into(),
            mask: Some("path.texture".into()),
            opacity: 0.85,
            mode: "mix".into(),
            contrast: 8.0,
            channels: "base_color,roughness".into(),
        },
    ];
    apply_all(&mut g, &stack_commands("soil.material", &stack, "out"))
        .expect("the layer chain is valid");
    crate::layout::arrange(&mut g);
    g
}

/// Where a terrain's heights come from.
pub enum TerrainSource<'a> {
    /// Fractal noise with this seed.
    Noise { seed: u64 },
    /// An image file (path relative to the graph's folder).
    Image { path: &'a str },
}

/// Terrain (G3.25): heights from noise or an image → ground mesh; grass
/// scattered where it is flat and low enough; grass and rock blended by
/// slope.
pub fn terrain(source: TerrainSource) -> Graph {
    let mut g = Graph::new();
    let tiles = matches!(source, TerrainSource::Noise { .. });
    let mut c = match source {
        TerrainSource::Noise { seed } => vec![
            add("noise", "heights"),
            set("heights", "size", json!(128)),
            set("heights", "scale", json!(3.0)),
            set("heights", "octaves", json!(6)),
            set("heights", "seed", json!(seed)),
        ],
        TerrainSource::Image { path } => {
            vec![add("image", "heights"), set("heights", "path", json!(path))]
        }
    };
    c.extend([
        add("terrain", "land"),
        set("land", "size", json!(100.0)),
        set("land", "resolution", json!(64)),
        set("land", "height", json!(12.0)),
        link("heights.texture", "land.height_map"),
        add("scatter", "grass_points"),
        set("grass_points", "density", json!(0.3)),
        set("grass_points", "seed", json!(11)),
        set("grass_points", "slope_max", json!(25.0)),
        set("grass_points", "height_min", json!(1.5)),
        set("grass_points", "height_max", json!(9.0)),
        set("grass_points", "scale_min", json!(0.8)),
        set("grass_points", "scale_max", json!(1.4)),
        link("land.geometry", "grass_points.geometry"),
        add("cross_quads", "tuft"),
        set("tuft", "width", json!(0.8)),
        set("tuft", "height", json!(0.6)),
        add("instance", "grass"),
        set("grass", "align", json!(false)),
        link("grass_points.points", "grass.points"),
        link("tuft.geometry", "grass.instance"),
        add("merge", "all"),
        link("land.geometry", "all.a"),
        link("grass.geometry", "all.b"),
        add("slope", "steep"),
        set("steep", "height_scale", json!(12.0)),
        set("steep", "extent", json!(100.0)),
        set("steep", "max_degrees", json!(35.0)),
        set("steep", "wrap", json!(tiles)),
        link("heights.texture", "steep.height"),
        add("material", "grass_mat"),
        set("grass_mat", "base_color", json!([0.16, 0.3, 0.08, 1.0])),
        set("grass_mat", "roughness", json!(0.85)),
        add("material", "rock_mat"),
        set("rock_mat", "base_color", json!([0.35, 0.33, 0.31, 1.0])),
        set("rock_mat", "roughness", json!(0.7)),
        add("layer", "rock_on_slopes"),
        link("grass_mat.material", "rock_on_slopes.base"),
        link("rock_mat.material", "rock_on_slopes.fill"),
        link("steep.texture", "rock_on_slopes.mask"),
        add("output", "out"),
        link("all.geometry", "out.geometry"),
        link("rock_on_slopes.material", "out.material"),
    ]);
    apply_all(&mut g, &c).expect("the terrain recipe is a valid graph");
    crate::layout::arrange(&mut g);
    g
}
