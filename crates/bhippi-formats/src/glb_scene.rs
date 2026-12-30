//! A glTF 2.0 binary (`.glb`) writer for things of many pieces, such as
//! vehicles (engine plan G3.48): named nodes with their own places, a mesh of
//! several materials on each, and one list of pictures that materials share.
//! What a file of this kind keeps to is in `docs/vehicles/CONTRACT.md`.

use serde_json::{Map, Value, json};

use crate::glb::{Binary, pack};

/// A picture that any material may name by its place in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneTexture {
    pub name: String,
    /// The file's bytes.
    pub bytes: Vec<u8>,
    /// `image/png` or `image/jpeg`.
    pub mime: &'static str,
}

/// A material; textures are places in [`Scene::textures`].
#[derive(Debug, Clone, PartialEq)]
pub struct SceneMaterial {
    pub name: String,
    /// Linear RGBA.
    pub base_color: [f32; 4],
    pub base_color_texture: Option<usize>,
    /// The UVs times this give the place in that picture: 1, unless finer
    /// pictures are tiled beside it.
    pub base_color_uv: f32,
    pub metallic: f32,
    pub roughness: f32,
    /// Green roughness, blue metallic.
    pub metal_rough_texture: Option<usize>,
    /// The UVs times this give the place in that picture, and in
    /// `clearcoat_texture`.
    pub metal_rough_uv: f32,
    /// Tangent space, green up.
    pub normal_texture: Option<usize>,
    pub normal_scale: f32,
    /// Red sky light, green edges, blue mud thrown by the wheels.
    pub occlusion_texture: Option<usize>,
    pub emissive: [f32; 3],
    /// Times `emissive`; over 1 for lamps.
    pub emissive_strength: f32,
    pub emissive_texture: Option<usize>,
    /// Lacquer over it, 0 to 1.
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    /// Red: how much of the lacquer is left. It may be the same picture as
    /// `metal_rough_texture`.
    pub clearcoat_texture: Option<usize>,
    /// Index of refraction.
    pub ior: f32,
    /// How much light goes through, 0 to 1.
    pub transmission: f32,
    /// Where the colour's alpha is below this there is nothing; 0: not cut out.
    pub cutoff: f32,
    /// The colour's alpha lets light through.
    pub blend: bool,
    pub double_sided: bool,
    /// What it is, for the live wear: `paint`, `metal`, `plastic`, `glass`,
    /// `rubber` or `none`.
    pub surface: &'static str,
    /// How much metal flake lies in the paint, 0 to 1.
    pub flakes: f32,
    /// Across, in metres.
    pub flake_size: f32,
    /// The UVs times this give the place in the vehicle's one wear map.
    pub wear_uv: f32,
    /// Linear RGB of the clean paint in the colour picture: another colour
    /// for it is `base_color` divided by this.
    pub paint: Option<[f32; 3]>,
    /// Which lamp it is, when it gives light. `emissive` stays what programs
    /// show that know nothing of lamps.
    pub lamp: Option<SceneLamp>,
    /// Its colour, roughness and relief are tiles of true size, brick after
    /// brick, and lie by the mesh's second UVs; its sky light and its stain
    /// lie by the first ones.
    pub tiled: bool,
    /// What weather left on a tiled one: its colour times this picture, where
    /// [`CLEAN`] of 255 is a clean place.
    pub stain_texture: Option<usize>,
    /// Of a plant: how light goes through it, its seasons, the wind.
    pub plant: Option<ScenePlant>,
}

/// What a plant's material says beside its colour: "What the file carries" in
/// `docs/plants/GUIDE.md`. The second UVs of such a mesh say how the wind
/// takes each point.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScenePlant {
    /// One of [`PLANT_KINDS`].
    pub kind: &'static str,
    /// Linear RGB: the share of the light behind it that comes through.
    pub through: [f32; 3],
    /// The colour of its underside is its own times this.
    pub under: [f32; 3],
    /// How many rows of its colour picture are seasons (0: none), and which
    /// one its UVs lie in.
    pub seasons: u32,
    pub season: u32,
    /// How many leaves are gone in each of spring, summer, autumn, late
    /// autumn and winter, 0 to 1: those whose own number is below it.
    pub gone: [f32; 5],
    /// How strongly the wind takes it: 0 not at all, 1 as others.
    pub wind: f32,
}

/// The value of a clean place in a `stain_texture` as it is stored: 0.8 once
/// it is linear, so that weather can bleach as well as darken.
pub const CLEAN: u8 = 231;

/// What a lamp of a vehicle can do: "Lamps" in `docs/vehicles/CONTRACT.md`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneLamp {
    /// `left` (+X), `right` or `both`.
    pub side: &'static str,
    /// Its functions, one of [`LAMP_FUNCTIONS`] each, with the light it gives
    /// then: linear RGB, already times its strength.
    pub gives: Vec<(&'static str, [f32; 3])>,
}

/// A place where light leaves a vehicle's lamps, for real lights in a scene.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneLight {
    /// `beam` (throws its light along `dir`), `spot` (one point) or `strip`
    /// (a line of points).
    pub kind: &'static str,
    /// The function it belongs to, one of [`LAMP_FUNCTIONS`]; its side is
    /// the sign of x.
    pub group: &'static str,
    /// In metres, in the coordinates of the node `body`.
    pub p: Vec<[f32; 3]>,
    /// Half its width, in metres.
    pub r: f32,
    pub dir: [f32; 3],
}

/// A place to look from, inside a vehicle or out: "Bridge". A name that
/// begins with `@` is a place for games instead: `@loot`, `@sit`; it is
/// written to the file's list `places`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneView {
    pub name: String,
    pub at: [f32; 3],
    /// What it looks at.
    pub to: [f32; 3],
}

impl Default for SceneMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_color: [0.8, 0.8, 0.8, 1.0],
            base_color_texture: None,
            base_color_uv: 1.0,
            metallic: 0.0,
            roughness: 0.6,
            metal_rough_texture: None,
            metal_rough_uv: 1.0,
            normal_texture: None,
            normal_scale: 1.0,
            occlusion_texture: None,
            emissive: [0.0; 3],
            emissive_strength: 1.0,
            emissive_texture: None,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            clearcoat_texture: None,
            ior: 1.5,
            transmission: 0.0,
            cutoff: 0.0,
            blend: false,
            double_sided: false,
            surface: "none",
            flakes: 0.0,
            flake_size: 0.000_35,
            wear_uv: 1.0,
            paint: None,
            lamp: None,
            tiled: false,
            stain_texture: None,
            plant: None,
        }
    }
}

/// Triangles of one material, in the coordinates of their node. Their order
/// is kept, so quads can be read back from pairs of triangles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    /// One per position.
    pub normals: Vec<[f32; 3]>,
    /// One per position, or none.
    pub uvs: Vec<[f32; 2]>,
    /// The second ones, for materials that are `tiled`: one per position, or
    /// none.
    pub uvs2: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub material: usize,
}

/// A part that may move by itself: its origin is where it turns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneNode {
    pub name: String,
    /// An earlier node; none: it stands in the scene itself.
    pub parent: Option<usize>,
    /// From its parent, metres.
    pub translation: [f32; 3],
    /// Written as one mesh with a primitive each.
    pub meshes: Vec<SceneMesh>,
    /// It looks like an earlier node, whose meshes are used once more; it has
    /// none of its own then.
    pub like: Option<usize>,
    /// How it moves, when it does.
    pub motion: Option<SceneMotion>,
    /// It turns about its own origin so that it keeps pointing at a place on
    /// another node: each half of a hydraulic cylinder.
    pub aim: Option<SceneAim>,
    /// Its motion goes by where another node is.
    pub follow: Option<SceneFollow>,
    /// Its meshes are the links of a belt, which run one after the other. Its
    /// motion is a `run` then.
    pub belt: Option<SceneBelt>,
    /// Of a wheel inside a belt: the belt's node, and how far that goes while
    /// the wheel turns once, in metres.
    pub on_belt: Option<(usize, f32)>,
}

/// The links of a belt and the way they go: "Belts that run" in
/// `docs/vehicles/CONTRACT.md`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneBelt {
    /// How many links there are.
    pub links: usize,
    /// Once round, in metres.
    pub length: f32,
    /// Places on the way, evenly spaced, the same number to each link: y, z
    /// and the turn about x in degrees, seen from the node. The links are
    /// drawn as they stand on the first of theirs each.
    pub path: Vec<[f32; 3]>,
    /// For each mesh of the node: which link each of its points is on.
    pub on: Vec<Vec<u16>>,
}

/// A place on another node, in that node's own coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneAim {
    pub node: usize,
    pub at: [f32; 3],
}

/// Pairs: where the other node is, rising, and where this one is then.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneFollow {
    pub node: usize,
    pub table: Vec<[f32; 2]>,
}

/// How a part of a vehicle moves: "Moving parts" in
/// `docs/vehicles/CONTRACT.md`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneMotion {
    /// `turn` (degrees), `slide` (metres), `spin` (turns by itself) or `run`
    /// (a belt).
    pub kind: &'static str,
    /// The way it turns about or slides along.
    pub axis: [f32; 3],
    /// Its ends; as it is written, it stands at 0. For `spin`: turns a
    /// second at rest and at full speed; for `run` metres a second.
    pub range: [f32; 2],
    /// What to call it: "Turret".
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    pub name: String,
    pub textures: Vec<SceneTexture>,
    pub materials: Vec<SceneMaterial>,
    pub nodes: Vec<SceneNode>,
    /// Kept with the node `body`.
    pub lights: Vec<SceneLight>,
    /// Kept with the node `body` as well.
    pub views: Vec<SceneView>,
}

const SURFACES: [&str; 6] = ["none", "paint", "metal", "plastic", "glass", "rubber"];
/// What a lamp can do.
pub const LAMP_FUNCTIONS: [&str; 10] =
    ["day", "beam", "high", "fog", "tail", "brake", "reverse", "turn", "flash", "engine"];
/// What a plant's material can be.
pub const PLANT_KINDS: [&str; 3] = ["wood", "leaf", "petal"];
const LAMP_SIDES: [&str; 3] = ["left", "right", "both"];
const MOTIONS: [&str; 4] = ["turn", "slide", "spin", "run"];
const LIGHT_KINDS: [&str; 3] = ["beam", "spot", "strip"];

/// An error when `name` is not in `list`.
fn known(of: &str, what: &str, name: &str, list: &[&str]) -> Result<(), String> {
    if list.contains(&name) {
        return Ok(());
    }
    Err(format!("{of}: `{name}` is no {what}; there are {}", list.join(", ")))
}

/// The shortest decimal that reads back as the same number: `0.4`, not
/// `0.4000000059604645`.
fn short(v: f32) -> Value {
    json!(v.to_string().parse::<f64>().unwrap_or_default())
}

fn shorts<const N: usize>(v: [f32; N]) -> Value {
    v.iter().map(|x| short(*x)).collect()
}

/// The scene as a `.glb` file. The same scene always gives the same bytes.
/// Pictures no material uses are left out.
pub fn write_scene(scene: &Scene) -> Result<Vec<u8>, String> {
    let mut bin = Binary::default();
    let mut used = Map::new();

    // Pictures, each once however many materials use it.
    let mut wanted = vec![false; scene.textures.len()];
    for m in &scene.materials {
        for slot in slots(m) {
            let Some(t) = slot else { continue };
            let Some(it) = wanted.get_mut(t) else {
                let there = wanted.len();
                return Err(format!("material `{}` names texture {t}, there are {there}", m.name));
            };
            *it = true;
        }
    }
    let (mut images, mut place) = (Vec::new(), vec![0; wanted.len()]);
    for (i, t) in scene.textures.iter().enumerate().filter(|(i, _)| wanted[*i]) {
        if t.bytes.is_empty() || !matches!(t.mime, "image/png" | "image/jpeg") {
            return Err(format!("texture `{}` is not a PNG or JPEG file", t.name));
        }
        place[i] = images.len();
        images.push(json!({
            "name": t.name, "mimeType": t.mime, "bufferView": bin.add(&t.bytes, None),
        }));
    }

    let mut materials = Vec::new();
    for m in &scene.materials {
        materials.push(material(m, &place, &mut used)?);
    }

    let mut accessors: Vec<Value> = Vec::new();
    let (mut nodes, mut meshes) = (Vec::new(), Vec::new());
    let mut children = vec![Vec::new(); scene.nodes.len()];
    let mut tops = Vec::new();
    // Belts: their links are nodes of their own, after all others.
    let (mut more, mut skins, mut animations) = (Vec::new(), Vec::new(), Vec::new());
    for (i, node) in scene.nodes.iter().enumerate() {
        match node.parent {
            Some(p) if p < i => children[p].push(i),
            Some(_) => return Err(format!("node `{}` comes before its parent", node.name)),
            None => tops.push(i),
        }
        if node.translation.iter().any(|v| !v.is_finite()) {
            return Err(format!("node `{}` has no place", node.name));
        }
        let mut out = json!({ "name": node.name });
        if let Some(m) = &node.motion {
            let of = format!("node `{}`", node.name);
            known(&of, "kind of motion", m.kind, &MOTIONS)?;
            if m.axis == [0.0; 3] || m.axis.iter().chain(&m.range).any(|v| !v.is_finite()) {
                return Err(format!("{of}: its motion has no axis, or no ends"));
            }
            out["extras"] = json!({ "dynamic": { "move": {
                "kind": m.kind, "axis": shorts(m.axis), "range": shorts(m.range), "name": m.name,
            } } });
        }
        let other = |k: usize| match scene.nodes.get(k).filter(|_| k != i) {
            Some(n) => Ok(&n.name),
            None => Err(format!("node `{}` goes by a node that is not there", node.name)),
        };
        if let Some(a) = &node.aim {
            out["extras"]["dynamic"]["aim"] = json!({ "node": other(a.node)?, "at": shorts(a.at) });
        }
        if let Some((belt, around)) = node.on_belt {
            let runs = scene.nodes.get(belt).is_some_and(|n| n.belt.is_some());
            if !runs || node.motion.is_none() || around.is_nan() || around <= 0.0 {
                return Err(format!("node `{}` turns with no belt", node.name));
            }
            out["extras"]["dynamic"]["move"]["belt"] =
                json!({ "node": other(belt)?, "around": short(around) });
        }
        if let Some(f) = &node.follow {
            let rises = f.table.windows(2).all(|p| p[0][0] < p[1][0]);
            if f.table.is_empty() || !rises || node.motion.is_none() {
                return Err(format!("node `{}` follows without a way or a table", node.name));
            }
            let table: Vec<Value> = f.table.iter().map(|p| shorts(*p)).collect();
            out["extras"]["dynamic"]["move"]["follow"] =
                json!({ "node": other(f.node)?, "table": table });
        }
        if node.translation != [0.0; 3] {
            out["translation"] = shorts(node.translation);
        }
        let mut primitives = Vec::new();
        if (node.motion.as_ref().is_some_and(|m| m.kind == "run")) != node.belt.is_some() {
            return Err(format!("node `{}`: a belt runs, and nothing else does", node.name));
        }
        if let Some(belt) = &node.belt {
            let at = std::iter::successors(Some(i), |k| scene.nodes[*k].parent)
                .map(|k| scene.nodes[k].translation)
                .fold([0.0; 3], |a, t| [a[0] + t[0], a[1] + t[1], a[2] + t[2]]);
            let first = scene.nodes.len() + more.len();
            let made = links(node, belt, at, first, &mut bin, &mut accessors)?;
            let own = &mut out["extras"]["dynamic"]["move"];
            own["length"] = short(belt.length);
            own["path"] = belt.path.iter().map(|p| shorts(*p)).collect();
            for (mesh, on) in node.meshes.iter().zip(&belt.on) {
                let mut placed = mesh.clone();
                for p in &mut placed.positions {
                    *p = [p[0] + at[0], p[1] + at[1], p[2] + at[2]];
                }
                let materials = scene.materials.len();
                let mut out = primitive(&placed, materials, &mut bin, &mut accessors)?;
                let own = bound(on, &mut bin, &mut accessors);
                (out["attributes"]["JOINTS_0"], out["attributes"]["WEIGHTS_0"]) = own;
                primitives.push(out);
            }
            children[i].extend(first..first + belt.links);
            more.extend(made.links);
            tops.push(scene.nodes.len() + more.len());
            let name = format!("{}_links", node.name);
            more.push(json!({ "name": name, "mesh": meshes.len(), "skin": skins.len() }));
            meshes.push(json!({ "name": name, "primitives": primitives }));
            let joints: Vec<usize> = (first..first + belt.links).collect();
            skins.push(json!({
                "name": node.name, "joints": joints, "skeleton": i,
                "inverseBindMatrices": made.binds,
            }));
            animations.push(made.run);
            nodes.push(out);
            continue;
        }
        if let Some(k) = node.like {
            let Some(mesh) =
                nodes.get(k).filter(|_| node.meshes.is_empty()).map(|n: &Value| &n["mesh"])
            else {
                return Err(format!("node `{}` is like no earlier one", node.name));
            };
            if !mesh.is_null() {
                out["mesh"] = mesh.clone();
            }
            nodes.push(out);
            continue;
        }
        for mesh in &node.meshes {
            let tiled = scene.materials.get(mesh.material).is_some_and(|m| m.tiled);
            if tiled && mesh.uvs2.is_empty() {
                return Err(format!("mesh `{}`: a tiled material needs second UVs", mesh.name));
            }
            primitives.push(primitive(mesh, scene.materials.len(), &mut bin, &mut accessors)?);
        }
        if !primitives.is_empty() {
            out["mesh"] = json!(meshes.len());
            meshes.push(json!({ "name": node.name, "primitives": primitives }));
        }
        nodes.push(out);
    }
    if meshes.is_empty() {
        return Err("the scene has no meshes".into());
    }
    if !scene.lights.is_empty() || !scene.views.is_empty() {
        let all: Result<Vec<Value>, String> = scene.lights.iter().map(light).collect();
        let body = nodes.iter_mut().find(|n| n["name"] == "body");
        let Some(body) = body else {
            return Err("lights and views belong to a node named `body`, and there is none".into());
        };
        let all = all?;
        if !all.is_empty() {
            body["extras"]["dynamic"]["lights"] = json!(all);
        }
        // `@loot` is no place to look from but one a game can use.
        let (places, views): (Vec<_>, Vec<_>) =
            scene.views.iter().partition(|v| v.name.starts_with('@'));
        if !views.is_empty() {
            let views: Vec<Value> = (views.iter())
                .map(|v| json!({ "n": v.name, "at": shorts(v.at), "to": shorts(v.to) }))
                .collect();
            body["extras"]["dynamic"]["views"] = json!(views);
        }
        if !places.is_empty() {
            let places: Vec<Value> = (places.iter())
                .map(|p| {
                    let yaw = (p.to[0] - p.at[0]).atan2(p.to[2] - p.at[2]).to_degrees();
                    json!({ "n": &p.name[1..], "at": shorts(p.at), "yaw": yaw.round() })
                })
                .collect();
            body["extras"]["dynamic"]["places"] = json!(places);
        }
    }
    for (node, own) in nodes.iter_mut().zip(children) {
        if !own.is_empty() {
            node["children"] = json!(own);
        }
    }
    nodes.append(&mut more);
    // One thing for programs that show a file as one.
    let top = nodes.len();
    nodes.push(json!({ "name": scene.name, "children": tops }));

    let mut root = json!({
        "asset": { "version": "2.0" },
        "scene": 0, "scenes": [{ "name": scene.name, "nodes": [top] }],
        "nodes": nodes, "meshes": meshes, "accessors": accessors, "bufferViews": bin.views,
        "buffers": [{ "byteLength": bin.bytes.len() }],
    });
    if !skins.is_empty() {
        root["skins"] = json!(skins);
        root["animations"] = json!(animations);
    }
    if !materials.is_empty() {
        root["materials"] = json!(materials);
    }
    if !images.is_empty() {
        root["textures"] =
            (0..images.len()).map(|i| json!({ "source": i, "sampler": 0 })).collect();
        root["samplers"] =
            json!([{ "magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497 }]);
        root["images"] = json!(images);
    }
    if !used.is_empty() {
        root["extensionsUsed"] = used.keys().cloned().collect();
    }
    pack(&root, &bin.bytes)
}

/// What a belt is in the file besides its meshes.
struct Links {
    /// A node for each link, where it stands at rest.
    links: Vec<Value>,
    /// The accessor of what brings a point of the scene to its link.
    binds: usize,
    /// The animation that takes each link to the place of the next one.
    run: Value,
}

/// The links of a belt whose node stands at `at` in the scene; the first of
/// them is the file's node number `first`.
fn links(
    node: &SceneNode,
    belt: &SceneBelt,
    at: [f32; 3],
    first: usize,
    bin: &mut Binary,
    accessors: &mut Vec<Value>,
) -> Result<Links, String> {
    let wrong = |what: &str| Err(format!("belt `{}`: {what}", node.name));
    let (n, all) = (belt.links, belt.path.len());
    if !(2..=65_535).contains(&n) || all < n || !all.is_multiple_of(n) {
        return wrong("its path has the same number of places for each of two links or more");
    }
    if belt.length.is_nan() || belt.length <= 0.0 || !belt.length.is_finite() {
        return wrong("it has no length");
    }
    if belt.path.as_flattened().iter().any(|v| !v.is_finite()) {
        return wrong("a place on its path is not a number");
    }
    let fits = |(m, on): (&SceneMesh, &Vec<u16>)| {
        m.positions.len() == on.len() && on.iter().all(|k| usize::from(*k) < n)
    };
    if belt.on.len() != node.meshes.len() || !node.meshes.iter().zip(&belt.on).all(fits) {
        return wrong("each point of its meshes is on one of its links");
    }
    if node.meshes.is_empty() {
        return wrong("it has no links to see");
    }
    // About x: where a link looks, as sine and cosine.
    let turn = |deg: f32, part: f64| (f64::from(deg).to_radians() * part).sin_cos();
    let half = |deg: f32| {
        let (s, c) = turn(deg, 0.5);
        [s as f32, 0.0, 0.0, c as f32]
    };
    let to = all / n;
    let mut nodes = Vec::with_capacity(n);
    let mut binds: Vec<[f32; 16]> = Vec::with_capacity(n);
    for (k, [y, z, deg]) in belt.path.iter().step_by(to).enumerate() {
        let mut out = json!({
            "name": format!("{}_{k:03}", node.name), "translation": shorts([0.0, *y, *z]),
        });
        if *deg != 0.0 {
            out["rotation"] = shorts(half(*deg));
        }
        nodes.push(out);
        // Back to the link's own place, then turned back.
        let (s, c) = turn(*deg, 1.0);
        let (y, z) = (f64::from(at[1]) + f64::from(*y), f64::from(at[2]) + f64::from(*z));
        let m = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, -s, 0.0],
            [0.0, s, c, 0.0],
            [-f64::from(at[0]), -(c * y + s * z), s * y - c * z, 1.0],
        ];
        let mut flat = [0.0; 16];
        flat.iter_mut().zip(m.as_flattened()).for_each(|(f, v)| *f = *v as f32);
        binds.push(flat);
    }
    let mut add = |bin: &mut Binary, bytes: &[u8], count: usize, kind: &str, ends: [f32; 2]| {
        let mut out = json!({
            "bufferView": bin.add(bytes, None), "componentType": 5126, "count": count, "type": kind,
        });
        if ends != [0.0; 2] {
            (out["min"], out["max"]) = (json!([short(ends[0])]), json!([short(ends[1])]));
        }
        accessors.push(out);
        accessors.len() - 1
    };
    let raw = |all: &[f32]| -> Vec<u8> { all.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let binds = add(bin, &raw(binds.as_flattened()), n, "MAT4", [0.0; 2]);
    // A metre a second, from each place of the path to the next.
    let lasts = belt.length / n as f32;
    let times: Vec<f32> = (0..=to).map(|k| lasts * k as f32 / to as f32).collect();
    let keys = add(bin, &raw(&times), to + 1, "SCALAR", [0.0, lasts]);
    let (mut channels, mut samplers) = (Vec::new(), Vec::new());
    for k in 0..n {
        let places: Vec<[f32; 3]> = (0..=to).map(|j| belt.path[(k * to + j) % all]).collect();
        let mut channel = |what: &str, output: usize| {
            channels.push(json!({
                "sampler": samplers.len(), "target": { "node": first + k, "path": what },
            }));
            samplers.push(json!({ "input": keys, "output": output }));
        };
        let way: Vec<f32> = places.iter().flat_map(|p| [0.0, p[0], p[1]]).collect();
        channel("translation", add(bin, &raw(&way), to + 1, "VEC3", [0.0; 2]));
        if places.iter().any(|p| p[2] != places[0][2]) {
            // Neighbours by the shorter way round: a turn runs on past 360.
            let mut turns: Vec<[f32; 4]> = places.iter().map(|p| half(p[2])).collect();
            for j in 1..turns.len() {
                let near: f32 = turns[j].iter().zip(&turns[j - 1]).map(|(a, b)| a * b).sum();
                if near < 0.0 {
                    turns[j] = turns[j].map(|v| -v);
                }
            }
            channel("rotation", add(bin, &raw(turns.as_flattened()), to + 1, "VEC4", [0.0; 2]));
        }
    }
    let run = json!({ "name": node.name, "channels": channels, "samplers": samplers });
    Ok(Links { links: nodes, binds, run })
}

/// Which link each point of a mesh is on, wholly: joints and weights.
fn bound(on: &[u16], bin: &mut Binary, accessors: &mut Vec<Value>) -> (Value, Value) {
    let small = on.iter().all(|k| *k < 256);
    let joints: Vec<u8> = if small {
        on.iter().flat_map(|k| [*k as u8, 0, 0, 0]).collect()
    } else {
        on.iter().flat_map(|k| [*k, 0, 0, 0]).flat_map(u16::to_le_bytes).collect()
    };
    let weights: Vec<u8> = on.iter().flat_map(|_| [255, 0, 0, 0]).collect();
    let mut add = |out: Value| {
        accessors.push(out);
        json!(accessors.len() - 1)
    };
    let joints = add(json!({
        "bufferView": bin.add(&joints, Some(34_962)),
        "componentType": if small { 5121 } else { 5123 }, "count": on.len(), "type": "VEC4",
    }));
    let weights = add(json!({
        "bufferView": bin.add(&weights, Some(34_962)), "componentType": 5121,
        "normalized": true, "count": on.len(), "type": "VEC4",
    }));
    (joints, weights)
}

fn slots(m: &SceneMaterial) -> [Option<usize>; 7] {
    [
        m.stain_texture,
        m.base_color_texture,
        m.metal_rough_texture,
        m.clearcoat_texture,
        m.normal_texture,
        m.occlusion_texture,
        m.emissive_texture,
    ]
}

fn material(
    m: &SceneMaterial,
    place: &[usize],
    used: &mut Map<String, Value>,
) -> Result<Value, String> {
    known(&format!("material `{}`", m.name), "surface", m.surface, &SURFACES)?;
    let numbers = [
        m.metallic,
        m.roughness,
        m.normal_scale,
        m.emissive_strength,
        m.clearcoat,
        m.clearcoat_roughness,
        m.ior,
        m.transmission,
        m.cutoff,
        m.flakes,
        m.flake_size,
        m.wear_uv,
        m.base_color_uv,
        m.metal_rough_uv,
    ];
    let paint = m.paint.iter().flatten();
    if numbers.iter().chain(&m.base_color).chain(&m.emissive).chain(paint).any(|v| !v.is_finite()) {
        return Err(format!("material `{}` has a value that is not a number", m.name));
    }
    let picture = |t: usize| json!({ "index": place[t] });
    // One that lies by the second UVs, where there are tiles.
    let tile = |t: usize| {
        let mut out = picture(t);
        if m.tiled {
            out["texCoord"] = json!(1);
        }
        out
    };
    // A picture with a measure of its own.
    let mut scaled = |t: usize, by: f32| {
        let mut out = tile(t);
        if (by - 1.0).abs() > 1e-9 {
            let s = short(by);
            out["extensions"] = json!({ "KHR_texture_transform": { "scale": [s, s] } });
            used.insert("KHR_texture_transform".into(), Value::Null);
        }
        out
    };
    let mut pbr = json!({
        "baseColorFactor": shorts(m.base_color),
        "metallicFactor": short(m.metallic), "roughnessFactor": short(m.roughness),
    });
    if let Some(t) = m.base_color_texture {
        pbr["baseColorTexture"] = scaled(t, m.base_color_uv);
    }
    if let Some(t) = m.metal_rough_texture {
        pbr["metallicRoughnessTexture"] = scaled(t, m.metal_rough_uv);
    }
    let coat = m.clearcoat_texture.map(|t| scaled(t, m.metal_rough_uv));
    let mut out = json!({ "name": m.name, "pbrMetallicRoughness": pbr });
    if let Some(t) = m.normal_texture {
        out["normalTexture"] = tile(t);
        if (m.normal_scale - 1.0).abs() > 1e-6 {
            out["normalTexture"]["scale"] = short(m.normal_scale);
        }
    }
    if let Some(t) = m.occlusion_texture {
        out["occlusionTexture"] = picture(t);
    }
    if let Some(t) = m.emissive_texture {
        out["emissiveTexture"] = picture(t);
    }
    let mut more = Map::new();
    if m.emissive.iter().any(|v| *v > 0.0) && m.emissive_strength > 0.0 {
        // The factor stays within 0 to 1, as the format asks.
        let most = m.emissive.iter().fold(1.0f32, |a, v| a.max(*v));
        out["emissiveFactor"] = shorts(m.emissive.map(|v| (v / most).max(0.0)));
        let strength = m.emissive_strength * most;
        if (strength - 1.0).abs() > 1e-6 {
            more.insert(
                "KHR_materials_emissive_strength".into(),
                json!({ "emissiveStrength": short(strength) }),
            );
        }
    }
    if m.clearcoat > 0.0 {
        let mut out = json!({
            "clearcoatFactor": short(m.clearcoat),
            "clearcoatRoughnessFactor": short(m.clearcoat_roughness),
        });
        if let Some(t) = coat {
            out["clearcoatTexture"] = t;
        }
        more.insert("KHR_materials_clearcoat".into(), out);
    }
    if (m.ior - 1.5).abs() > 1e-6 {
        more.insert("KHR_materials_ior".into(), json!({ "ior": short(m.ior) }));
    }
    if m.transmission > 0.0 {
        more.insert(
            "KHR_materials_transmission".into(),
            json!({ "transmissionFactor": short(m.transmission) }),
        );
    }
    if !more.is_empty() {
        for name in more.keys() {
            used.insert(name.clone(), Value::Null);
        }
        out["extensions"] = more.into();
    }
    if m.cutoff > 0.0 {
        out["alphaMode"] = json!("MASK");
        out["alphaCutoff"] = short(m.cutoff);
    } else if m.blend {
        out["alphaMode"] = json!("BLEND");
    }
    if m.double_sided {
        out["doubleSided"] = json!(true);
    }
    let plain = m.surface == "none" && m.flakes <= 0.0 && (m.wear_uv - 1.0).abs() <= 1e-9;
    let more = m.lamp.is_some() || m.stain_texture.is_some() || m.plant.is_some();
    if !plain || m.paint.is_some() || more {
        let mut own = json!({ "surface": m.surface, "wear_uv": short(m.wear_uv) });
        if let Some(t) = m.stain_texture {
            own["stain"] = picture(t);
        }
        if m.flakes > 0.0 {
            own["flakes"] = short(m.flakes);
            own["flake_size_mm"] = short((m.flake_size * 1e7).round() / 1e4);
        }
        if let Some(c) = m.paint {
            own["paint"] = shorts(c);
        }
        if let Some(l) = &m.lamp {
            own["lamp"] = lamp(&format!("material `{}`", m.name), l)?;
        }
        if let Some(p) = &m.plant {
            let of = format!("material `{}`", m.name);
            known(&of, "kind of plant material", p.kind, &PLANT_KINDS)?;
            let numbers = p.through.iter().chain(&p.under).chain(&p.gone).chain([&p.wind]);
            if numbers.into_iter().any(|v| !v.is_finite() || *v < 0.0) {
                return Err(format!("{of}: what it says of the plant is numbers from 0 up"));
            }
            own["plant"] = json!({
                "kind": p.kind, "through": shorts(p.through), "under": shorts(p.under),
                "seasons": p.seasons, "season": p.season, "gone": shorts(p.gone),
                "wind": short(p.wind),
            });
        }
        out["extras"] = json!({ "dynamic": own });
    }
    Ok(out)
}

fn lamp(of: &str, l: &SceneLamp) -> Result<Value, String> {
    known(of, "side of a lamp", l.side, &LAMP_SIDES)?;
    if l.gives.is_empty() {
        return Err(format!("{of}: its lamp has no function"));
    }
    let mut out = Map::new();
    out.insert("side".into(), json!(l.side));
    for (function, light) in &l.gives {
        known(of, "function of a lamp", function, &LAMP_FUNCTIONS)?;
        if light.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err(format!("{of}: the light of `{function}` is three numbers from 0 up"));
        }
        if out.insert((*function).into(), shorts(*light)).is_some() {
            return Err(format!("{of}: its lamp has `{function}` twice"));
        }
    }
    Ok(out.into())
}

fn light(l: &SceneLight) -> Result<Value, String> {
    let of = format!("a light of `{}`", l.group);
    known(&of, "kind of light", l.kind, &LIGHT_KINDS)?;
    known("a light", "function of a lamp", l.group, &LAMP_FUNCTIONS)?;
    let numbers = l.p.as_flattened().iter().chain(&l.dir).chain([&l.r]);
    if l.p.is_empty() || numbers.into_iter().any(|v| !v.is_finite()) || l.r < 0.0 {
        return Err(format!("{of} has no place, or a value that is not a number"));
    }
    if l.dir == [0.0; 3] {
        return Err(format!("{of} has no direction"));
    }
    let p: Value = l.p.iter().map(|p| shorts(*p)).collect();
    Ok(json!({
        "kind": l.kind, "group": l.group, "p": p, "r": short(l.r), "dir": shorts(l.dir),
    }))
}

fn primitive(
    mesh: &SceneMesh,
    materials: usize,
    bin: &mut Binary,
    accessors: &mut Vec<Value>,
) -> Result<Value, String> {
    let wrong = |what: &str| Err(format!("mesh `{}`: {what}", mesh.name));
    let n = mesh.positions.len();
    if n == 0 || mesh.indices.is_empty() {
        return wrong("it has no faces");
    }
    let fits = |uvs: &Vec<[f32; 2]>| uvs.is_empty() || uvs.len() == n;
    if mesh.normals.len() != n || !fits(&mesh.uvs) || !fits(&mesh.uvs2) {
        return wrong("normals and UVs must match the positions");
    }
    if !mesh.indices.len().is_multiple_of(3) || mesh.indices.iter().any(|i| *i as usize >= n) {
        return wrong("a triangle names a vertex the mesh does not have");
    }
    if mesh.material >= materials {
        return wrong("there is no such material");
    }
    let all = mesh.positions.as_flattened().iter().chain(mesh.normals.as_flattened());
    let uvs = mesh.uvs.as_flattened().iter().chain(mesh.uvs2.as_flattened());
    if all.chain(uvs).any(|v| !v.is_finite()) {
        return wrong("a value is not a number");
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &mesh.positions {
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    let mut add = |accessor: Value| {
        accessors.push(accessor);
        accessors.len() - 1
    };
    let mut attributes = json!({
        "POSITION": add(json!({
            "bufferView": bin.floats(&mesh.positions), "componentType": 5126, "count": n,
            "type": "VEC3", "min": lo, "max": hi,
        })),
        "NORMAL": add(json!({
            "bufferView": bin.floats(&mesh.normals), "componentType": 5126, "count": n,
            "type": "VEC3",
        })),
    });
    if !mesh.uvs.is_empty() {
        attributes["TEXCOORD_0"] = json!(add(json!({
            "bufferView": bin.floats(&mesh.uvs), "componentType": 5126, "count": n,
            "type": "VEC2",
        })));
    }
    if !mesh.uvs2.is_empty() {
        attributes["TEXCOORD_1"] = json!(add(json!({
            "bufferView": bin.floats(&mesh.uvs2), "componentType": 5126, "count": n,
            "type": "VEC2",
        })));
    }
    // Two bytes for each number where they fit; 65535 itself is kept free,
    // as the format asks.
    let (bytes, kind): (Vec<u8>, u32) = if n < 65_535 {
        (mesh.indices.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect(), 5123)
    } else {
        (mesh.indices.iter().flat_map(|i| i.to_le_bytes()).collect(), 5125)
    };
    let indices = add(json!({
        "bufferView": bin.add(&bytes, Some(34_963)), "componentType": kind,
        "count": mesh.indices.len(), "type": "SCALAR",
    }));
    let mut out =
        json!({ "attributes": attributes, "indices": indices, "material": mesh.material });
    if !mesh.name.is_empty() {
        out["extras"] = json!({ "name": mesh.name });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LampFunction, LampShape, LampSide, MoveKind, Surface};

    fn picture(name: &str, rgba: [u8; 4]) -> SceneTexture {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 2, image::Rgba(rgba))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        SceneTexture { name: name.into(), bytes: out.into_inner(), mime: "image/png" }
    }

    /// Two squares side by side, the second starting at another corner: only
    /// their order says which triangles belong together.
    fn quads(material: usize) -> SceneMesh {
        SceneMesh {
            name: "panel".into(),
            positions: vec![
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 1., 0.],
                [0., 1., 0.],
                [2., 0., 0.],
                [2., 1., 0.],
            ],
            normals: vec![[0., 0., 1.]; 6],
            uvs: vec![[0., 1.], [4., 1.], [4., 0.], [0., 0.], [8., 1.], [8., 0.]],
            indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 2, 4, 2, 1],
            material,
            ..SceneMesh::default()
        }
    }

    fn vehicle() -> Scene {
        let paint = SceneMaterial {
            name: "paint".into(),
            base_color: [0.5, 0.02, 0.03, 1.0],
            metallic: 0.25,
            roughness: 0.42,
            normal_texture: Some(1),
            occlusion_texture: Some(0),
            clearcoat: 1.0,
            clearcoat_roughness: 0.04,
            ior: 1.52,
            surface: "paint",
            flakes: 0.7,
            flake_size: 0.0004,
            wear_uv: 0.125,
            ..SceneMaterial::default()
        };
        let lamp = SceneMaterial {
            name: "lamp".into(),
            occlusion_texture: Some(0),
            emissive: [3.0, 1.5, 0.0],
            emissive_strength: 2.0,
            transmission: 0.8,
            blend: true,
            double_sided: true,
            lamp: Some(SceneLamp {
                side: "left",
                gives: vec![("day", [6.0, 5.8, 5.5]), ("turn", [9.0, 2.9, 0.18])],
            }),
            ..SceneMaterial::default()
        };
        let node = |name: &str, parent, translation, meshes| SceneNode {
            name: name.into(),
            parent,
            translation,
            meshes,
            ..SceneNode::default()
        };
        Scene {
            name: "car".into(),
            textures: vec![
                picture("guide", [255, 0, 128, 255]),
                picture("orange peel", [128, 128, 255, 255]),
                picture("nobody uses it", [1, 2, 3, 255]),
            ],
            materials: vec![paint, lamp],
            nodes: vec![
                node("body", None, [0.; 3], vec![quads(0), quads(1)]),
                node("wheel_fl", Some(0), [0.8, 0.35, 1.4], vec![quads(0)]),
            ],
            lights: vec![
                SceneLight {
                    kind: "beam",
                    group: "beam",
                    p: vec![[0.71, 0.66, 2.05]],
                    r: 0.027,
                    dir: [0.05, 0.0, 1.0],
                },
                SceneLight {
                    kind: "strip",
                    group: "turn",
                    p: vec![[0.62, 0.7, 2.1], [0.8, 0.72, 1.98]],
                    r: 0.003,
                    dir: [0.05, 0.0, 1.0],
                },
            ],
            ..Scene::default()
        }
    }

    /// The JSON part of a file.
    fn json_of(bytes: &[u8]) -> Value {
        let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        serde_json::from_slice(&bytes[20..20 + n]).unwrap()
    }

    /// As the example in `docs/vehicles/CONTRACT.md` has them.
    #[test]
    fn lamps_are_written_as_the_contract_says() {
        let file = json_of(&write_scene(&vehicle()).unwrap());
        assert_eq!(
            file["materials"][1]["extras"]["dynamic"],
            json!({ "surface": "none", "wear_uv": 1.0, "lamp": {
                "side": "left", "day": [6.0, 5.8, 5.5], "turn": [9.0, 2.9, 0.18] } })
        );
        assert!(file["materials"][0]["extras"]["dynamic"].get("lamp").is_none());
        assert_eq!(
            file["nodes"][0]["extras"],
            json!({ "dynamic": { "lights": [
                { "kind": "beam", "group": "beam", "p": [[0.71, 0.66, 2.05]], "r": 0.027,
                  "dir": [0.05, 0.0, 1.0] },
                { "kind": "strip", "group": "turn", "p": [[0.62, 0.7, 2.1], [0.8, 0.72, 1.98]],
                  "r": 0.003, "dir": [0.05, 0.0, 1.0] } ] } })
        );
        // Without any the file is as it always was.
        let mut plain = vehicle();
        plain.lights.clear();
        plain.materials[1].lamp = None;
        let file = json_of(&write_scene(&plain).unwrap());
        assert!(file["nodes"][0].get("extras").is_none());
        assert!(file["materials"][1].get("extras").is_none());
    }

    fn read_back(name: &str, bytes: Vec<u8>) -> crate::Model {
        let path = std::env::temp_dir().join(format!("bhippi-{name}-{}.glb", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let model = crate::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        model
    }

    #[test]
    fn a_vehicle_reads_back_with_its_parts_places_and_materials() {
        let scene = vehicle();
        let bytes = write_scene(&scene).unwrap();
        assert_eq!(bytes, write_scene(&scene).unwrap(), "the same bytes every time");
        let model = read_back("scene", bytes);
        assert!(model.warnings.is_empty(), "{:?}", model.warnings);
        // Two pictures, though three materials' slots name them and one is
        // left over.
        assert_eq!(model.textures.len(), 2);
        let names: Vec<_> = model.bones.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["car", "body", "wheel_fl"]);
        assert_eq!(model.meshes.len(), 3);
        // The order of triangles, so quads can be found again.
        assert!(model.meshes.iter().all(|m| m.indices == quads(0).indices));
        // The wheel stands where its node says.
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
        assert!(near(model.meshes[2].positions[0], [0.8, 0.35, 1.4]));
        let on = |mesh: usize| model.bones[model.meshes[mesh].node.unwrap()].name.as_str();
        assert_eq!([on(0), on(1), on(2)], ["body", "body", "wheel_fl"], "what a game moves it by");

        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let paint = &model.materials[0];
        assert!(close(paint.clearcoat, 1.0) && close(paint.clearcoat_roughness, 0.04));
        assert!(close(paint.ior, 1.52) && close(paint.metallic, 0.25));
        assert!(close(paint.flakes, 0.7) && (paint.flake_size - 0.0004).abs() < 1e-7);
        assert_eq!((paint.surface, paint.wear_uv), (Surface::Paint, 0.125));
        assert!(paint.occlusion_texture.is_some() && paint.normal_texture.is_some());
        assert_eq!(paint.metal_rough_texture, None);
        let lamp = &model.materials[1];
        assert_eq!(lamp.surface, Surface::None);
        assert!(close(lamp.emissive[0], 6.0) && close(lamp.emissive[1], 3.0));
        assert!(close(lamp.transmission, 0.8));
        assert_eq!((lamp.clearcoat, lamp.flakes, lamp.wear_uv), (0.0, 0.0, 1.0));
        let does = lamp.lamp.expect("it is a lamp");
        assert_eq!(does.side, LampSide::Left);
        assert_eq!(does.gives(LampFunction::Day), Some([6.0, 5.8, 5.5]));
        assert_eq!(does.gives(LampFunction::Turn), Some([9.0, 2.9, 0.18]));
        assert_eq!(does.gives(LampFunction::Tail), None);
        assert_eq!(paint.lamp, None);
        // Where the light leaves it, fixed to the body.
        let [beam, turn] = &model.lights[..] else { panic!("{:?}", model.lights) };
        assert_eq!((beam.shape, beam.function), (LampShape::Beam, LampFunction::Beam));
        assert_eq!((turn.shape, turn.function), (LampShape::Strip, LampFunction::Turn));
        assert_eq!(turn.points, [[0.62, 0.7, 2.1], [0.8, 0.72, 1.98]]);
        assert!(close(beam.radius, 0.027) && close(beam.dir[2], 0.998_75), "{:?}", beam.dir);
        assert_eq!(model.bones[turn.node.unwrap()].name, "body");

        // And through the form a model is passed on and cached in.
        let again = crate::wire::decode(&crate::wire::encode(&model)).unwrap();
        assert_eq!((again.materials, again.lights), (model.materials, model.lights));
    }

    /// A turret with its barrel, a wheel that spins, a place to look from.
    #[test]
    fn what_can_move_and_where_to_look_from_read_back() {
        let mut scene = vehicle();
        scene.nodes[0].translation = [0.0, 0.5, 2.0];
        let moving = |kind, axis, range, name: &str| {
            Some(SceneMotion { kind, axis, range, name: name.into() })
        };
        let part = |name: &str, parent, motion| SceneNode {
            name: name.into(),
            parent: Some(parent),
            translation: [0.0, 1.0, 0.0],
            meshes: vec![quads(0)],
            motion,
            ..SceneNode::default()
        };
        scene.nodes[1].motion = moving("spin", [1.0, 0.0, 0.0], [0.0, 8.0], "");
        let turret = moving("turn", [0.0, 1.0, 0.0], [-180.0, 180.0], "Turret");
        scene.nodes.push(part("turret", 0, turret));
        let recoils = moving("slide", [0.0, 0.0, -2.0], [0.0, 0.3], "Barrel");
        scene.nodes.push(part("turret_barrel", 2, recoils));
        let view = |name: &str, at, to| SceneView { name: name.into(), at, to };
        scene.views = vec![view("Seat", [0.3, 1.1, -2.0], [0.3, 1.0, 1.0])];
        let model = read_back("moves", write_scene(&scene).unwrap());
        let found: Vec<_> = (model.moves.iter())
            .map(|m| (model.bones[m.node].name.as_str(), m.kind, m.axis, m.range, m.name.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                // Without a name of its own it goes by its node's.
                ("wheel_fl", MoveKind::Spin, [1.0, 0.0, 0.0], [0.0, 8.0], "wheel_fl"),
                ("turret", MoveKind::Turn, [0.0, 1.0, 0.0], [-180.0, 180.0], "Turret"),
                ("turret_barrel", MoveKind::Slide, [0.0, 0.0, -1.0], [0.0, 0.3], "Barrel"),
            ]
        );
        let [seat] = &model.views[..] else { panic!("{:?}", model.views) };
        assert_eq!(
            (seat.name.as_str(), seat.at, seat.to),
            ("Seat", [0.3, 1.6, 0.0], [0.3, 1.5, 3.0])
        );
        assert_eq!(model.bones[seat.node].name, "body");
        let again = crate::wire::decode(&crate::wire::encode(&model)).unwrap();
        assert_eq!((again.moves, again.views), (model.moves, model.views));
    }

    /// A boom, the cylinder that lifts it and a link that goes along.
    #[test]
    fn cylinders_point_at_booms_and_links_go_by_them() {
        let mut scene = vehicle();
        let turn = SceneMotion {
            kind: "turn",
            axis: [-1.0, 0.0, 0.0],
            range: [0.0, 60.0],
            name: "Boom".into(),
        };
        let part = |name: &str| SceneNode {
            name: name.into(),
            parent: Some(0),
            translation: [0.0, 1.0, 0.0],
            meshes: vec![quads(0)],
            ..SceneNode::default()
        };
        let boom = scene.nodes.len();
        scene.nodes.push(SceneNode { motion: Some(turn.clone()), ..part("boom") });
        let aim = SceneAim { node: boom, at: [0.0, 0.2, 1.5] };
        scene.nodes.push(SceneNode { aim: Some(aim), ..part("barrel") });
        let table = vec![[0.0, 0.0], [30.0, -12.5], [60.0, -40.0]];
        let follow = Some(SceneFollow { node: boom, table: table.clone() });
        scene.nodes.push(SceneNode { motion: Some(turn), follow: follow.clone(), ..part("link") });
        let model = read_back("aims", write_scene(&scene).unwrap());
        let bone = |name: &str| model.bones.iter().position(|b| b.name == name).unwrap();
        let aim = crate::Aim { node: bone("barrel"), to: bone("boom"), at: [0.0, 0.2, 1.5] };
        let link = crate::Follow { node: bone("link"), lead: bone("boom"), table };
        assert_eq!((&model.aims[..], &model.follows[..]), (&[aim][..], &[link][..]));
        let at = |v: f32| model.follows[0].at(v);
        assert_eq!([-9.0, 15.0, 60.0, 90.0].map(at), [0.0, -6.25, -40.0, -40.0]);
        let again = crate::wire::decode(&crate::wire::encode(&model)).unwrap();
        assert_eq!((again.aims, again.follows), (model.aims, model.follows));
        // Nothing goes by itself, by nothing, or without a way.
        let last = scene.nodes.len() - 1;
        let bad = |change: fn(&mut SceneNode)| {
            let mut s = scene.clone();
            change(&mut s.nodes[last]);
            write_scene(&s).unwrap_err()
        };
        assert!(bad(|n| n.aim = Some(SceneAim { node: 99, at: [0.0; 3] })).contains("not there"));
        assert!(bad(|n| n.motion = None).contains("without a way"));
        assert!(bad(|n| n.follow = Some(SceneFollow::default())).contains("without a way"));
    }

    /// The colour picture alone laid down more often than the rest.
    #[test]
    fn the_colour_picture_has_a_scale_of_its_own() {
        let mut scene = vehicle();
        let paint = &mut scene.materials[0];
        (paint.base_color_texture, paint.base_color_uv) = (Some(2), 0.25);
        let model = read_back("livery", write_scene(&scene).unwrap());
        assert_eq!(model.materials[0].base_color_uv, 0.25);
        assert_eq!(model.meshes[0].uvs, quads(0).uvs, "the other maps lie as they did");
        let again = crate::wire::decode(&crate::wire::encode(&model)).unwrap();
        assert_eq!(again.materials, model.materials);
        // Where nothing else lies on the surface the UVs say it all.
        scene.materials[0] = SceneMaterial {
            name: "sign".into(),
            base_color_texture: Some(2),
            base_color_uv: 0.25,
            ..SceneMaterial::default()
        };
        let model = read_back("sign", write_scene(&scene).unwrap());
        assert_eq!(model.materials[0].base_color_uv, 1.0);
        assert_eq!(model.meshes[0].uvs[4], [2.0, 0.25]);
    }

    /// Dirt, streaks and rubbed lacquer that the pictures have already.
    #[test]
    fn baked_wear_reads_back() {
        let mut scene = vehicle();
        let paint = &mut scene.materials[0];
        paint.base_color = [1.0; 4];
        (paint.base_color_texture, paint.base_color_uv) = (Some(2), 0.25);
        (paint.metal_rough_texture, paint.metal_rough_uv) = (Some(0), 0.5);
        (paint.clearcoat_texture, paint.paint) = (Some(0), Some([0.5, 0.02, 0.03]));
        let model = read_back("worn", write_scene(&scene).unwrap());
        let worn = &model.materials[0];
        assert_eq!((worn.base_color_uv, worn.metal_rough_uv), (0.25, 0.5));
        assert_eq!((worn.coat_in_red, worn.paint), (true, Some([0.5, 0.02, 0.03])));
        assert_eq!(model.meshes[0].uvs, quads(0).uvs, "the other maps lie as they did");
        let clean = &model.materials[1];
        assert_eq!((clean.metal_rough_uv, clean.coat_in_red, clean.paint), (1.0, false, None));
        let again = crate::wire::decode(&crate::wire::encode(&model)).unwrap();
        assert_eq!(again.materials, model.materials);
        // Another picture is not taken for it.
        scene.materials[0].clearcoat_texture = Some(2);
        let model = read_back("worn coat", write_scene(&scene).unwrap());
        assert!(!model.materials[0].coat_in_red);
        // Both laid down more often than anything: the UVs say it for one,
        // and the other keeps to what is left of it.
        scene.materials[0] = SceneMaterial {
            name: "sign".into(),
            base_color_texture: Some(2),
            base_color_uv: 0.25,
            metal_rough_texture: Some(0),
            metal_rough_uv: 0.5,
            ..SceneMaterial::default()
        };
        let model = read_back("worn sign", write_scene(&scene).unwrap());
        assert_eq!(model.meshes[0].uvs[4], [2.0, 0.25]);
        assert_eq!(
            (model.materials[0].base_color_uv, model.materials[0].metal_rough_uv),
            (1.0, 2.0)
        );
    }

    /// A body that stands somewhere else, and what a later version may say.
    #[test]
    fn lights_stand_where_their_node_puts_them_and_strange_words_are_passed_over() {
        let mut scene = vehicle();
        scene.nodes[0].translation = [0.0, 0.5, 2.0];
        let bytes = write_scene(&scene).unwrap();
        let model = read_back("moved", bytes.clone());
        assert_eq!(model.lights[1].points, [[0.62, 1.2, 4.1], [0.8, 1.22, 3.98]]);

        // Words of the same length, so the file stays whole.
        let swap = |bytes: &[u8], from: &str, to: &str| {
            let at = bytes.windows(from.len()).position(|w| w == from.as_bytes()).unwrap();
            [&bytes[..at], to.as_bytes(), &bytes[at + from.len()..]].concat()
        };
        let odd = swap(&bytes, "\"kind\":\"beam\"", "\"kind\":\"glow\"");
        let odd = swap(&odd, "\"day\":", "\"dim\":");
        let model = read_back("odd", odd);
        assert_eq!(model.lights.len(), 1, "{:?}", model.lights);
        let lamp = model.materials[1].lamp.unwrap();
        assert_eq!(lamp.gives(LampFunction::Day), None);
        assert!(lamp.gives(LampFunction::Turn).is_some());
    }

    #[test]
    fn the_writer_and_the_reader_know_the_same_words() {
        assert_eq!(LAMP_FUNCTIONS, LampFunction::ALL.map(LampFunction::name));
        assert!(LampSide::ALL.iter().all(|s| LAMP_SIDES.contains(&s.name())));
        assert_eq!(LIGHT_KINDS, LampShape::ALL.map(LampShape::name));
        assert_eq!(MOTIONS, MoveKind::ALL.map(MoveKind::name));
        assert_eq!(SURFACES, Surface::ALL.map(Surface::name));
    }

    #[test]
    fn what_does_not_fit_is_refused_by_name() {
        let refused = |change: &dyn Fn(&mut Scene)| {
            let mut scene = vehicle();
            change(&mut scene);
            write_scene(&scene).unwrap_err()
        };
        assert!(refused(&|s| s.materials[0].surface = "wood").contains("`wood`"));
        assert!(refused(&|s| s.materials[0].normal_texture = Some(9)).contains("texture 9"));
        assert!(refused(&|s| s.nodes[0].parent = Some(1)).contains("`body`"));
        assert!(refused(&|s| s.nodes[1].meshes[0].material = 5).contains("material"));
        assert!(refused(&|s| s.nodes[1].meshes[0].indices[3] = 60).contains("`panel`"));
        assert!(refused(&|s| s.nodes[1].meshes[0].uvs[0][0] = f32::NAN).contains("number"));
        assert!(refused(&|s| s.nodes.clear()).contains("no meshes"));

        let lamp = |change: &dyn Fn(&mut SceneLamp)| {
            refused(&|s| change(s.materials[1].lamp.as_mut().unwrap()))
        };
        assert!(lamp(&|l| l.side = "front").contains("`front`"));
        assert!(lamp(&|l| l.gives[1].0 = "blinker").contains("there are day, beam"));
        assert!(lamp(&|l| l.gives[1].0 = "day").contains("`day` twice"));
        assert!(lamp(&|l| l.gives[0].1[2] = -1.0).contains("`day`"));
        assert!(lamp(&|l| l.gives.clear()).contains("no function"));
        assert!(refused(&|s| s.lights[0].kind = "bulb").contains("`bulb`"));
        assert!(refused(&|s| s.lights[0].group = "front").contains("`front`"));
        assert!(refused(&|s| s.lights[1].p.clear()).contains("no place"));
        assert!(refused(&|s| s.lights[1].dir = [0.0; 3]).contains("no direction"));
        assert!(refused(&|s| s.nodes[0].name = "hull".into()).contains("`body`"));

        let belt = |change: &dyn Fn(&mut SceneNode)| {
            refused(&|s| {
                s.nodes.push(belt());
                change(&mut s.nodes[2]);
            })
        };
        assert!(belt(&|n| n.motion = None).contains("a belt runs"));
        assert!(belt(&|n| n.belt = None).contains("a belt runs"));
        let bent = |change: &dyn Fn(&mut SceneBelt)| belt(&|n| change(n.belt.as_mut().unwrap()));
        assert!(bent(&|b| b.path.truncate(15)).contains("same number of places"));
        assert!(bent(&|b| b.length = 0.0).contains("no length"));
        assert!(bent(&|b| b.path[3][2] = f32::NAN).contains("not a number"));
        assert!(bent(&|b| b.on[0][5] = 4).contains("on one of its links"));
        let wheel = |s: &mut Scene| s.nodes[1].on_belt = Some((0, 1.0));
        assert!(refused(&wheel).contains("turns with no belt"));
    }

    /// Four links round a square of a metre, a plate each, on the body.
    fn belt() -> SceneNode {
        let mut path = Vec::new();
        for k in 0..16u8 {
            let (side, f) = (k / 4, f32::from(k % 4) / 4.0);
            let [y, z] = match side {
                0 => [0.0, 1.0 - f],
                1 => [f, 0.0],
                2 => [1.0, f],
                _ => [1.0 - f, 1.0],
            };
            path.push([y, z, 90.0 * (f32::from(side) + f)]);
        }
        // As they stand at rest: the corners of each about its own place.
        let (mut mesh, mut on) = (quads(0), Vec::new());
        (mesh.positions, mesh.normals, mesh.uvs, mesh.indices) = Default::default();
        for k in 0..4u16 {
            let [y, z, deg] = path[usize::from(k) * 4];
            let (s, c) = deg.to_radians().sin_cos();
            for [x, w] in [[-0.2, -0.1], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.1]] {
                mesh.positions.push([x, y - s * w, z + c * w]);
                mesh.normals.push([0.0, c, s]);
                mesh.uvs.push([x, w]);
                on.push(k);
            }
            let i = u32::from(k) * 4;
            mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
        }
        let run = SceneMotion {
            kind: "run",
            axis: [1.0, 0.0, 0.0],
            range: [0.0, 14.0],
            name: "Track".into(),
        };
        SceneNode {
            name: "track_l".into(),
            parent: Some(0),
            translation: [1.0, 0.2, 0.5],
            meshes: vec![mesh],
            motion: Some(run),
            belt: Some(SceneBelt { links: 4, length: 4.0, path, on: vec![on] }),
            ..SceneNode::default()
        }
    }

    /// A tank's track: its links are bones, its mesh hangs on them.
    #[test]
    fn the_links_of_a_belt_read_back_and_run_round() {
        let mut scene = vehicle();
        scene.nodes[0].translation = [0.0, 0.5, 2.0];
        scene.nodes[1].motion = Some(SceneMotion {
            kind: "spin",
            axis: [1.0, 0.0, 0.0],
            range: [0.0, 8.0],
            name: "Wheels".into(),
        });
        scene.nodes[1].on_belt = Some((2, 2.25));
        scene.nodes.push(belt());
        let bytes = write_scene(&scene).unwrap();
        assert_eq!(bytes, write_scene(&scene).unwrap(), "the same bytes each time");
        let model = read_back("belt", bytes);
        let bone = |name: &str| model.bones.iter().position(|b| b.name == name).unwrap();
        let [wheel, run] = &model.moves[..] else { panic!("{:?}", model.moves) };
        assert_eq!((wheel.kind, wheel.belt), (MoveKind::Spin, Some((run.node, 2.25))));
        assert_eq!(run.belt, None);
        assert_eq!((run.node, run.kind, run.range), (bone("track_l"), MoveKind::Run, [0.0, 14.0]));
        let [track] = &model.belts[..] else { panic!("{:?}", model.belts) };
        assert_eq!((track.node, track.length, track.path.len()), (run.node, 4.0, 16));
        let names = track.links.iter().map(|b| model.bones[*b].name.as_str());
        assert!(names.eq(["track_l_000", "track_l_001", "track_l_002", "track_l_003"]));
        // Its own animation is for programs that know no belts.
        assert!(model.clips.is_empty() && model.meshes[0].skin.is_none());

        // Drawn where it was put: node, body and all.
        let mesh = model.meshes.iter().find(|m| m.skin.is_some()).unwrap();
        let skin = mesh.skin.as_ref().unwrap();
        assert!(skin.skinned && skin.bones == track.links);
        let was = &scene.nodes[2].meshes[0];
        for (p, q) in mesh.positions.iter().zip(&was.positions) {
            let q = [q[0] + 1.0, q[1] + 0.7, q[2] + 2.5];
            assert!((0..3).all(|k| (p[k] - q[k]).abs() < 1e-5), "{p:?} {q:?}");
        }
        // A link on, each stands where the next one was; half a link on,
        // between them; and once round all are back.
        for (k, next) in [(0, 1), (1, 2), (3, 0)] {
            let [at, there] = [track.at(k, 0.25), track.at(next, 0.0)];
            assert!((0..2).all(|i| (at[i] - there[i]).abs() < 1e-5), "{at:?} {there:?}");
            assert!((at[2] - there[2]).rem_euclid(360.0) < 1e-3, "{at:?} {there:?}");
        }
        assert_eq!(track.at(0, 0.125), [0.0, 0.5, 45.0]);
        assert_eq!(track.at(2, 1.0), track.at(2, 0.0));
        let last = track.at(3, 0.24);
        assert!(last[2] > 355.0 && last[2] < 360.0, "it turns on, not back: {last:?}");

        let again = crate::wire::decode(&crate::wire::encode(&model)).unwrap();
        assert_eq!((again.moves, again.belts), (model.moves, model.belts));
    }
}
