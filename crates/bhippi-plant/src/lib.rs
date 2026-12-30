//! The plant maker (engine plan G3.52): trees, bushes, hedges, palms,
//! climbers, flowers and grasses from a settings file each. A file says how a
//! plant grows, which leaf and which bark it has, its age, its season and its
//! chance; this makes its model out of quads. What the words mean is in
//! `docs/plants/GUIDE.md`. All of it is our own work: CC0.

mod bark;
mod cactus;
mod canes;
mod card;
mod dress;
mod fill;
mod flowers;
mod fronds;
mod fruit;
mod green;
mod grow;
mod joint;
mod leaf;
mod log;
mod math;
mod mesh;
mod pic;
pub mod spec;
mod spray;
mod trunk;
mod tuft;
mod wood;

use bhippi_formats::glb_scene::{
    Scene, SceneMaterial, SceneNode, ScenePlant, SceneTexture, write_scene,
};

use crate::math::noise;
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

/// The lightest version, for forests far away: two crossed quads with a
/// picture of the plant from two sides in five seasons.
pub fn card(s: &Spec, fetch: Fetch<'_>) -> Result<Plant, String> {
    card::make(s, &make(s, true, fetch)?)
}

/// Makes a plant; `far`: its light version for a world, under 8,000
/// triangles.
pub fn make(s: &Spec, far: bool, fetch: Fetch<'_>) -> Result<Plant, String> {
    let s = &spec::aged(s);
    let bark: BarkSpec = spec::load(&s.bark, "bark", fetch)?;
    let bark = bark.aged(s.age);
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
        "tuft" => tuft::grow(s)?,
        "canes" => canes::grow(s)?,
        "log" => log::grow(s)?,
        "cactus" => cactus::grow(s)?,
        o => return Err(format!("no habit is called {o}")),
    };
    let twig = hex(&bark.twig)?;
    let mut book = Book { scene: Scene { name: s.name.clone(), ..Scene::default() } };
    // One picture of bark goes once round the trunk, or as often as keeps it
    // sharp.
    let around = std::f64::consts::TAU * s.trunk.r;
    let turns = (around / 3.4).ceil().max(1.0);
    let wide = around / turns;
    let side = match () {
        () if far => 512,
        () if wide > 1.25 => 2048,
        () => 1024,
    };
    let trunk = s.trunk.stems <= 1 && s.trunk.r > 0.045;
    // Thin ones get a longer piece before it comes again.
    let tall = if far || side > 1024 { 1 } else { 2 };
    let near = trunk && !far && turns < 1.5;
    let mut shown = bark::draw(
        &bark,
        wide,
        side,
        tall,
        if near && s.foot.is_none() { bark::Foot::Color } else { bark::Foot::None },
    )?;
    let low = match (&s.foot, near) {
        (Some((kind, edge)), true) => {
            let other: BarkSpec = spec::load(kind, "bark", fetch)?;
            Some(bark::draw(&bark, wide, side, tall, bark::Foot::Other(&other, *edge))?)
        }
        _ => None,
    };
    let boughs =
        if bark.young.is_empty() { bark.finer() } else { spec::load(&bark.young, "bark", fetch)? };
    let small = 0.55;
    let fit = wood::Fit {
        strong: s.trunk.r * 0.32,
        wide: small,
        thin: 0.022_f64.min(s.trunk.r * 0.25),
        detail: match () {
            () if !far => 1.0,
            // A stump is all wood.
            () if s.log.is_some() => 0.55,
            () => 0.15,
        },
        turns,
        tall: tall as f64,
    };
    if s.broken > 0.0 {
        grow::broken(&mut g, s.broken, s.seed);
    }
    if far && s.frond.is_none() && s.tuft.is_none() {
        grow::thinned(&mut g, 40);
    }
    if far && s.tuft.is_some() {
        grow::coarse(&mut g);
    }
    if !far && s.habit == "spread" {
        joint::sink(&mut g, (s.trunk.r * 0.13).clamp(0.030, 0.075));
    }
    let mut woods = wood::Wood::default();
    let ridges = !far && bark.deep >= 0.004 && s.trunk.r >= 0.09 && s.trunk.belly < 0.2;
    let ridges = ridges || low.is_some();
    let gap = if low.is_some() { [0.034, 0.15] } else { bark.gap };
    let both = (ridges.then_some((&shown.relief, gap)), low.as_ref().map(|b| &b.relief));
    let (mut ends, mut bare) = (Mesh::default(), Mesh::default());
    let mut skins = [Mesh::default(), Mesh::default()];
    match (&s.log, &s.cactus) {
        (Some(l), _) if l.long > 0.0 => {
            let on = (&shown.relief, wide, turns, tall as f64);
            let to = [&mut woods.bark, &mut bare, &mut woods.young];
            for (ring, axis, torn) in log::lie(s, l, &g, on, fit.detail, to) {
                log::cap(&mut ends, &ring, axis, torn, s.seed as i64);
            }
        }
        (Some(l), _) => {
            wood::mesh(&g, s, &fit, both, &mut woods);
            let last = if woods.bark.q.is_empty() { &mut woods.foot } else { &mut woods.bark };
            let ring = log::end_of(last, l.torn[1].then_some(s.trunk.r * l.thin), s.seed as i64);
            log::cap(&mut ends, &ring, math::Y, l.torn[1], s.seed as i64);
        }
        (_, Some(c)) => skins = cactus::mesh(s, c, &g, far),
        _ => wood::mesh(&g, s, &fit, both, &mut woods),
    }
    if !far {
        fronds::boots(s, &g, &mut woods.young, small);
    }
    let wood::Wood { mut foot, bark: mut wood, mut young, mut thin } = woods;
    let ask = green::Ask { far, twig };
    let mut kinds: Vec<(&Leaves, LeafSpec, Vec<grow::Shoot>)> = Vec::new();
    let bare_wood = s.log.is_some() || s.cactus.is_some() || s.broken > 0.0;
    if let Some(l) = leaf.filter(|_| !bare_wood) {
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
    if let Some(h) = &s.head {
        let (m, one) = flowers::heads(&mut book, s, h, &flowers::places(s, h, &g), far, &mut thin)?;
        greens.extend([m, Mesh::default()]);
        dressed.push(one);
    }
    let fruit =
        s.fruit.as_ref().filter(|_| !far).map(|f| fruit::grow(s, f, &g)).unwrap_or_default();
    // Another bark higher up: it changes in patches.
    let mut upper = Mesh::default();
    if let Some((_, from)) = &s.upper {
        let edge = s.height * from;
        let high = |p: math::V| {
            // In tongues, as paper comes off.
            let round = p.z.atan2(p.x);
            let far = |k: f64, y: f64, seed: i64| {
                noise(round * k + 40.0, p.y * y + 40.0, 9999, 9999, seed) - 0.5
            };
            let rag = far(1.4, 1.1, 5) * 1.4 + far(5.0, 3.0, 6) * 0.7 + far(15.0, 9.0, 7) * 0.35;
            p.y > edge + rag * (s.height * 0.10).min(edge * 0.9)
        };
        upper = wood.split(high);
        upper.join(foot.split(high));
    }
    if far {
        young.join(std::mem::take(&mut wood));
        young.join(foot.clone());
        young.join(std::mem::take(&mut upper));
    }

    let rough = book.picture("bark_rough", shown.rough);
    let relief = book.picture("bark_relief", shown.normal);
    let on_bark = |book: &mut Book, name: &str, c: usize, r: usize, n: usize| {
        book.material(SceneMaterial {
            name: name.into(),
            base_color: [1.0; 4],
            base_color_texture: Some(c),
            metal_rough_texture: Some(r),
            normal_texture: Some(n),
            roughness: 1.0,
            plant: wood_like(s.wind),
            ..SceneMaterial::default()
        })
    };
    let mut meshes = Vec::new();
    let has_foot = !far && !foot.q.is_empty() && (shown.foot.is_some() || low.is_some());
    if let (true, Some(b)) = (has_foot, low) {
        let c = book.picture("bark_foot", b.color);
        let r = book.picture("bark_foot_rough", b.rough);
        let n = book.picture("bark_foot_relief", b.normal);
        let m = on_bark(&mut book, "bark at the foot", c, r, n);
        meshes.push(foot.scene("foot", m));
    } else if let (true, Some(low)) = (has_foot, shown.foot.take()) {
        let c = book.picture("bark_foot", low);
        let m = on_bark(&mut book, "bark at the foot", c, rough, relief);
        meshes.push(foot.scene("foot", m));
    } else if !far {
        wood.join(foot.clone());
    }
    if !wood.q.is_empty() || far {
        let c = book.picture("bark", shown.color);
        let m = on_bark(&mut book, "bark", c, rough, relief);
        let all = if far { &young } else { &wood };
        if !all.q.is_empty() {
            meshes.push(all.scene("bark", m));
        }
    }
    if let (Some(l), false) = (&s.log, ends.q.is_empty()) {
        let [c, n] = log::cut(l, s.trunk.r, s.seed)?;
        let c = book.picture("cut", c.jpeg(true, 88)?);
        let n = book.picture("cut_relief", n.jpeg(false, 88)?);
        let m = book.material(SceneMaterial {
            name: "cut wood".into(),
            base_color: [1.0; 4],
            base_color_texture: Some(c),
            normal_texture: Some(n),
            roughness: 0.86,
            ..SceneMaterial::default()
        });
        meshes.push(ends.scene("ends", m));
    }
    if let (Some(cactus), false) = (&s.cactus, skins[0].q.is_empty()) {
        let [c, n] = cactus::paint(cactus, s.seed)?;
        let c = book.picture("skin", c.jpeg(true, 88)?);
        let n = book.picture("skin_relief", n.jpeg(false, 88)?);
        let m = book.material(SceneMaterial {
            name: "skin".into(),
            base_color: [1.0; 4],
            base_color_texture: Some(c),
            normal_texture: Some(n),
            roughness: 0.55,
            plant: wood_like(s.wind),
            ..SceneMaterial::default()
        });
        meshes.push(skins[0].scene("skin", m));
        let m = book.material(SceneMaterial {
            name: "spines".into(),
            base_color: color(hex(&cactus.spine_color)?),
            roughness: 0.6,
            plant: wood_like(s.wind),
            ..SceneMaterial::default()
        });
        if !skins[1].q.is_empty() {
            meshes.push(skins[1].scene("spines", m));
        }
    }
    let other = |book: &mut Book,
                 name: &str,
                 b: &BarkSpec,
                 wide: f64,
                 tall: usize|
     -> Result<usize, String> {
        let shown = bark::draw(b, wide, 1024, tall, bark::Foot::None)?;
        let c = book.picture(name, shown.color);
        let r = book.picture(&format!("{name}_rough"), shown.rough);
        let n = book.picture(&format!("{name}_relief"), shown.normal);
        Ok(on_bark(book, name, c, r, n))
    };
    if !young.q.is_empty() && !far {
        let m = other(&mut book, "boughs", &boughs, small, 1)?;
        meshes.push(young.scene("boughs", m));
    }
    if !bare.q.is_empty() {
        let b: BarkSpec = spec::load("dead", "bark", fetch)?;
        let m = other(&mut book, "bare", &b, wide, 1)?;
        meshes.push(bare.scene("bare", m));
    }
    if let (Some((kind, from)), false) = (&s.upper, upper.q.is_empty()) {
        let b: BarkSpec = spec::load(kind, "bark", fetch)?;
        let m = other(&mut book, "upper", &b, wide * (1.0 - 0.7 * from), tall)?;
        meshes.push(upper.scene("upper", m));
    }
    let on_thin = book.material(SceneMaterial {
        name: "twig".into(),
        base_color: color(twig),
        roughness: 0.8,
        plant: wood_like(s.wind),
        ..SceneMaterial::default()
    });
    if !thin.q.is_empty() {
        meshes.push(thin.scene("twigs", on_thin));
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
    let mut all = vec![&wood, &thin, &upper, &young, &ends, &bare, &skins[0], &skins[1]];
    if !far && has_foot {
        all.push(&foot);
    }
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
