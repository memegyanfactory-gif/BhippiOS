//! The plant maker (engine plan G3.52): trees, bushes, hedges, palms,
//! climbers, flowers and grasses from a settings file each. A file says how a
//! plant grows, which leaf and which bark it has, its age, its season and its
//! chance; this makes its model out of quads. What the words mean is in
//! `docs/plants/GUIDE.md`. All of it is our own work: CC0.

mod bark;
mod dress;
mod fill;
mod fronds;
mod fruit;
mod green;
mod grow;
mod leaf;
mod math;
mod mesh;
mod pic;
pub mod spec;
mod spray;
mod wood;

use bhippi_formats::glb_scene::{
    Scene, SceneMaterial, SceneNode, ScenePlant, SceneTexture, write_scene,
};

use crate::math::hash;
use crate::mesh::Mesh;
use crate::spec::{BarkSpec, Fetch, LeafSpec, Leaves, Spec, hex};

/// How a plant's file ends.
pub const FILE: &str = ".plant.json";
pub const LICENCE: &str = "CC0-1.0";

/// A finished plant.
pub struct Plant {
    pub scene: Scene,
    pub quads: usize,
    pub points: usize,
    pub leaves: usize,
    /// Quads of the wood, of thin shoots, of leaves and of their pictures.
    pub parts: [usize; 4],
    /// Across, up, long, in metres.
    pub size: [f32; 3],
}

impl Plant {
    pub fn glb(&self) -> Result<Vec<u8>, String> {
        write_scene(&self.scene)
    }
}

/// Reads settings; `fetch` gives the files they name, such as
/// `leaves/oak.leaf.json`.
pub fn read_with(text: &str, fetch: Fetch<'_>) -> Result<Spec, String> {
    let all = spec::whole(text, "plant", fetch)?;
    let s: Spec = serde_json::from_value(all).map_err(|e| e.to_string())?;
    if s.format != "bhippi-plant" || s.version != 1 {
        return Err("this is no bhippi-plant of version 1".into());
    }
    let good = |x: f64| x.is_finite() && x > 0.0;
    if !good(s.height) || !good(s.crown.width) || !good(s.trunk.r) || s.height > 130.0 {
        return Err("a plant has a height, a crown's width and a trunk's radius above 0".into());
    }
    Ok(s)
}

/// Gets files from a folder that holds `plants`, `leaves` and `barks`.
pub fn beside(folder: &std::path::Path) -> impl Fn(&str) -> Result<String, String> + use<> {
    let folder = folder.to_path_buf();
    move |name: &str| std::fs::read_to_string(folder.join(name)).map_err(|e| format!("{name}: {e}"))
}

struct Book {
    scene: Scene,
}

impl Book {
    fn picture(&mut self, name: &str, bytes: Vec<u8>) -> usize {
        let mime = if bytes.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
        self.scene.textures.push(SceneTexture { name: name.into(), bytes, mime });
        self.scene.textures.len() - 1
    }

    fn material(&mut self, m: SceneMaterial) -> usize {
        self.scene.materials.push(m);
        self.scene.materials.len() - 1
    }
}

/// What wood says of itself: the wind takes it, no light comes through.
fn wood_like(wind: f64) -> Option<ScenePlant> {
    Some(ScenePlant { kind: "wood", under: [1.0; 3], wind: wind as f32, ..ScenePlant::default() })
}

fn color(c: [f64; 3]) -> [f32; 4] {
    [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]
}

/// Makes a plant; `far`: its light version for a world, under 8,000
/// triangles.
pub fn make(s: &Spec, far: bool, fetch: Fetch<'_>) -> Result<Plant, String> {
    let bark: BarkSpec = spec::load(&s.bark, "bark", fetch)?;
    let leaf: Option<LeafSpec> = match s.leaf.kind.as_str() {
        "" => None,
        kind => Some(spec::load(kind, "leaf", fetch)?),
    };
    let mut g = match s.habit.as_str() {
        "spread" => grow::spread(s)?,
        "tiers" => grow::tiers(s)?,
        "fronds" => fronds::grow(s)?,
        "fill" => fill::fill(s)?,
        "climb" => fill::climb(s)?,
        o => return Err(format!("no habit is called {o}")),
    };
    let twig = hex(&bark.twig)?;
    let mut book = Book { scene: Scene { name: s.name.clone(), ..Scene::default() } };
    let (mut wood, mut thin) = (Mesh::default(), Mesh::default());
    let fit = wood::Fit {
        wide: bark.wide,
        thin: 0.022_f64.min(s.trunk.r * 0.25),
        detail: if far { 0.3 } else { 1.0 },
    };
    if far {
        grow::thinned(&mut g, 90);
    }
    wood::mesh(&g, s, &fit, &mut wood, &mut thin);
    let ask = green::Ask { far, twig };
    let mut kinds: Vec<(&Leaves, LeafSpec, Vec<grow::Shoot>)> = Vec::new();
    if let Some(l) = leaf {
        kinds.push((&s.leaf, l, g.shoots.clone()));
    }
    if let Some(f) = &s.flower {
        kinds.push((f, spec::load(&f.kind, "leaf", fetch)?, grow::flowering(s, f, &g)));
    }
    let (mut greens, mut dressed, mut leaves) = (Vec::new(), Vec::new(), 0);
    for (o, l, shoots) in &kinds {
        let (all, meshes, n) = green::dressed(&mut book, s, o, l, &g, shoots, ask, &mut thin)?;
        greens.extend(all);
        dressed.extend(meshes);
        leaves += n;
    }
    let fruit =
        s.fruit.as_ref().filter(|_| !far).map(|f| fruit::grow(s, f, &g)).unwrap_or_default();
    // Another bark higher up: it changes in patches.
    let mut upper = Mesh::default();
    if let Some((_, from)) = &s.upper {
        let edge = s.height * from;
        upper = wood.split(|p| {
            let own = hash(
                (p.x * 97.0).round() as i64,
                (p.y * 31.0).round() as i64,
                (p.z * 97.0).round() as i64,
            );
            p.y > edge + (own - 0.5) * s.height * 0.12
        });
    }

    let side = if far { 512 } else { 1024 };
    let pics = bark::draw(&bark, side)?;
    let (c, r, n) = (
        book.picture("bark", pics.color),
        book.picture("bark_rough", pics.rough),
        book.picture("bark_relief", pics.normal),
    );
    let on_bark = book.material(SceneMaterial {
        name: "bark".into(),
        base_color: [1.0; 4],
        base_color_texture: Some(c),
        metal_rough_texture: Some(r),
        normal_texture: Some(n),
        roughness: 1.0,
        plant: wood_like(s.wind),
        ..SceneMaterial::default()
    });
    let mut on_upper = on_bark;
    if let Some((kind, _)) = &s.upper {
        let pics = bark::draw(&spec::load(kind, "bark", fetch)?, side)?;
        let c = book.picture("upper", pics.color);
        let r = book.picture("upper_rough", pics.rough);
        let n = book.picture("upper_relief", pics.normal);
        on_upper = book.material(SceneMaterial {
            name: "upper bark".into(),
            base_color: [1.0; 4],
            base_color_texture: Some(c),
            metal_rough_texture: Some(r),
            normal_texture: Some(n),
            roughness: 1.0,
            plant: wood_like(s.wind),
            ..SceneMaterial::default()
        });
    }
    let on_thin = book.material(SceneMaterial {
        name: "twig".into(),
        base_color: color(twig),
        roughness: 0.8,
        plant: wood_like(s.wind),
        ..SceneMaterial::default()
    });
    let mut meshes = vec![wood.scene("bark", on_bark)];
    if !thin.q.is_empty() {
        meshes.push(thin.scene("twigs", on_thin));
    }
    if !upper.q.is_empty() {
        meshes.push(upper.scene("upper", on_upper));
    }
    if let Some(f) = &s.fruit {
        for (k, m) in fruit.iter().enumerate().filter(|(_, m)| !m.q.is_empty()) {
            let own = if k == 0 || f.second.is_empty() { &f.color } else { &f.second };
            let on = book.material(SceneMaterial {
                name: "fruit".into(),
                base_color: color(hex(own)?),
                roughness: f.rough as f32,
                plant: wood_like(s.wind),
                ..SceneMaterial::default()
            });
            meshes.push(m.scene("fruit", on));
        }
    }
    meshes.extend(dressed);
    let mut all = vec![&wood, &thin, &upper];
    all.extend(&fruit);
    let woods: usize = all.iter().map(|m| m.q.len()).sum();
    all.extend(&greens);
    let quads: usize = all.iter().map(|m| m.q.len()).sum();
    let points = all.iter().map(|m| m.p.len()).sum();
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in all.iter().flat_map(|m| &m.p) {
        for (i, x) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[i] = lo[i].min(x);
            hi[i] = hi[i].max(x);
        }
    }
    let size = [0, 1, 2].map(|i| (hi[i] - if i == 1 { 0.0 } else { lo[i] }) as f32);
    book.scene.nodes.push(SceneNode { name: "body".into(), meshes, ..SceneNode::default() });
    let cut: usize = greens.iter().step_by(2).map(|m| m.q.len()).sum();
    let parts = [woods - thin.q.len(), thin.q.len(), cut, quads - woods - cut];
    Ok(Plant { scene: book.scene, parts, quads, points, leaves, size })
}
