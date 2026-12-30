//! The plant maker (engine plan G3.52): trees, bushes, hedges, palms,
//! climbers, flowers and grasses from a settings file each. A file says how a
//! plant grows, which leaf and which bark it has, its age, its season and its
//! chance; this makes its model out of quads. What the words mean is in
//! `docs/plants/GUIDE.md`. All of it is our own work: CC0.

mod bark;
mod dress;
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

use crate::mesh::Mesh;
use crate::spec::{BarkSpec, Fetch, LeafSpec, Spec, hex};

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
        o => return Err(format!("no habit is called {o}")),
    };
    let twig = hex(&bark.twig)?;
    let mut book = Book { scene: Scene { name: s.name.clone(), ..Scene::default() } };
    let (mut wood, mut thin, mut green) =
        (Mesh::default(), Mesh::default(), dress::Green::default());
    let fit = wood::Fit {
        wide: bark.wide,
        thin: 0.022_f64.min(s.trunk.r * 0.25),
        detail: if far { 0.3 } else { 1.0 },
    };
    if far {
        grow::thinned(&mut g, 90);
    }
    wood::mesh(&g, s, &fit, &mut wood, &mut thin);
    let mut looks = None;
    if let Some(l) = &leaf {
        let paint = leaf::pictures(l, 256)?;
        let summer = Spec { season: "summer".into(), ..s.clone() };
        let spray = spray::draw(&dress::Dress::new(&summer, l), &paint[0], twig, 224)?;
        dress::Dress::new(s, l).shoots(&g, &spray, far.then_some(2600), &mut green, &mut thin);
        looks = Some((paint, spray));
    }

    let pics = bark::draw(&bark, if far { 512 } else { 1024 })?;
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
    if let (Some(l), Some((paint, spray))) = (&leaf, looks) {
        let green_like = SceneMaterial {
            base_color: [1.0; 4],
            roughness: l.rough as f32,
            double_sided: true,
            plant: Some(ScenePlant {
                kind: "leaf",
                through: l.through.map(|x| x as f32),
                under: [0.9, 0.7, 1.6].map(|k| (1.0 + k * l.under) as f32),
                seasons: 4,
                season: match s.season.as_str() {
                    "spring" => 0,
                    "autumn" => 2,
                    _ => 1,
                },
                gone: if l.evergreen { [0.0; 5] } else { [0.14, 0.0, 0.10, 0.55, 1.0] },
                wind: s.wind as f32,
            }),
            ..SceneMaterial::default()
        };
        if !green.leaf.q.is_empty() {
            let c = book.picture("leaf", paint[0].jpeg(true, 90)?);
            let n = book.picture("leaf_relief", paint[1].jpeg(false, 88)?);
            let m = book.material(SceneMaterial {
                name: "leaf".into(),
                base_color_texture: Some(c),
                normal_texture: Some(n),
                ..green_like.clone()
            });
            meshes.push(green.leaf.scene("leaves", m));
        }
        if !green.spray.q.is_empty() {
            let c = book.picture("spray", spray.color);
            let n = book.picture("spray_relief", spray.normal);
            let m = book.material(SceneMaterial {
                name: "spray".into(),
                base_color_texture: Some(c),
                normal_texture: Some(n),
                cutoff: 0.4,
                roughness: l.rough.max(0.72) as f32,
                ..green_like
            });
            meshes.push(green.spray.scene("sprays", m));
        }
    }
    let all = [&wood, &thin, &green.leaf, &green.spray];
    let quads = all.iter().map(|m| m.q.len()).sum();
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
    let parts = all.map(|m| m.q.len());
    Ok(Plant { scene: book.scene, parts, quads, points, leaves: green.n, size })
}
