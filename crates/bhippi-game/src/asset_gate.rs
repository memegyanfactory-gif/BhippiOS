//! The asset gate (engine plan G3.15, acceptance C18): an asset is ready for
//! a scene when its shape is closed and faces out, it has a believable size
//! and stands on its pivot, its UVs do not overlap, its textures are there
//! and it keeps to its budget. Works on any model file the readers open;
//! what an asset should be comes from the plan's content list.

use std::collections::HashMap;
use std::path::Path;

use bhippi_engine::files::kinds::{ContentItem, Pivot, PlanFile};
use bhippi_engine::world::EngineError;
use bhippi_formats::Model;
use bhippi_geom::Polys;
use bhippi_geom::polys::{V3, cross, dot, length, normalize, sub};
use bhippi_texture::uv::{UvTri, overlapping_pairs};
use serde::Serialize;
use serde_json::{Value, json};

use crate::gate::Item;

/// Bigger than this in any direction, or smaller than [`TOO_SMALL`], is a
/// wrong scale when the plan gives no size.
const TOO_BIG: f32 = 50.0;
const TOO_SMALL: f32 = 0.005;
/// How far a size may be off the plan's.
const SIZE_SLACK: f32 = 0.25;
/// Triangles an asset may have when the plan says nothing.
const TRIANGLES: u64 = 100_000;
/// Shapes over this many triangles are not checked edge by edge.
const MOST_CHECKED: usize = 3_000_000;
/// A model of this many separate parts is a machine: its parts touch, lie on
/// and run through each other in thousands of places.
const MANY_PARTS: usize = 200;
/// In such a model turned faces are only a note, up to this share of its
/// surface.
const TURNED_SHARE: f64 = 0.001;
/// Two faces that run the same way along the edge they share and whose
/// normals agree this well lie on each other; neither is turned over.
const SAME_WAY: f64 = 0.9;

/// What an asset is meant to be.
#[derive(Debug, Clone, PartialEq)]
pub struct Expect {
    pub size_m: Option<[f32; 3]>,
    pub triangles: u64,
    pub texture_mb: Option<u32>,
    pub pivot: Pivot,
    /// Leaves, cloth, terrain: borders are meant.
    pub open: bool,
    /// Mirrored or tiling parts share their place in the texture.
    pub shared_uvs: bool,
}

impl Default for Expect {
    fn default() -> Self {
        Self {
            size_m: None,
            triangles: TRIANGLES,
            texture_mb: None,
            pivot: Pivot::Base,
            open: false,
            shared_uvs: false,
        }
    }
}

impl Expect {
    /// What the project's plan says about `file` (defaults when it has no
    /// plan or does not list it).
    pub fn from_plan(root: &Path, file: &str) -> Self {
        let plan = std::fs::read_to_string(root.join("plan.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<PlanFile>(&t).ok());
        let Some(plan) = plan else { return Self::default() };
        let item = plan.content.iter().find(|c| c.file.as_deref() == Some(file));
        Self::of(item, &plan)
    }

    fn of(item: Option<&ContentItem>, plan: &PlanFile) -> Self {
        let whole = plan.budgets.as_ref();
        let mut e = Self {
            triangles: whole.map_or(TRIANGLES, |b| b.triangles.min(TRIANGLES)),
            texture_mb: whole.map(|b| b.texture_mb),
            ..Self::default()
        };
        if let Some(i) = item {
            e.size_m = i.size_m;
            e.triangles = i.triangles.unwrap_or(e.triangles);
            (e.pivot, e.open, e.shared_uvs) = (i.pivot, i.open, i.shared_uvs);
        }
        e
    }
}

/// An asset measured and judged.
#[derive(Debug, Clone, Serialize)]
pub struct AssetCheck {
    pub file: String,
    pub passed: bool,
    pub items: Vec<Item>,
    /// Worth a look, but not a reason to refuse.
    pub notes: Vec<String>,
    pub facts: Value,
}

/// Reads and checks one model file. `shown` is its path as the project
/// names it.
pub fn check_asset(path: &Path, shown: &str, expect: &Expect) -> Result<AssetCheck, EngineError> {
    let model = bhippi_formats::read(path).map_err(|e| {
        EngineError::new("bad_model", shown, e.to_string())
            .fix("Give a 3D file that exists (glb, gltf, fbx, obj, usd, blend, …).")
    })?;
    Ok(check_model(&model, shown, expect))
}

pub fn check_model(model: &Model, shown: &str, expect: &Expect) -> AssetCheck {
    let mut items = Vec::new();
    let mut notes = Vec::new();
    let mut item = |check: &str, problems: Vec<String>| {
        items.push(Item { check: check.into(), ok: problems.is_empty(), problems });
    };
    let (lo, hi) = model.bounds().unwrap_or_default();
    let size = [0, 1, 2].map(|k| hi[k] - lo[k]);
    let longest = size.iter().copied().fold(0.0, f32::max);

    // Shape.
    let soup = Soup::of(model, longest);
    let shape = soup.as_ref().map(Soup::check);
    match &shape {
        Some(s) => {
            item("no holes", if expect.open { vec![] } else { s.holes.clone() });
            if expect.open && !s.holes.is_empty() {
                notes.push(format!("{} open borders, as the plan allows", s.holes.len()));
            }
            item("every face points out", s.flipped.clone());
            notes.extend(s.crumbs.clone());
            if s.stacked > 0 {
                notes.push(format!("{} edges of faces that lie on each other", s.stacked));
            }
            if s.crowded > 0 {
                notes.push(format!(
                    "{} edges are shared by more than two faces: parts touch exactly there",
                    s.crowded
                ));
            }
        }
        None if model.stats.triangles == 0 => {
            item("no holes", vec!["nothing_drawn: the file has no faces".into()])
        }
        None => item(
            "no holes",
            vec![format!(
                "not_checked: {} triangles is more than the {MOST_CHECKED} this check reads; reduce the model",
                model.stats.triangles
            )],
        ),
    }

    // Size and pivot.
    item("believable size", wrong_scale(size, longest, expect.size_m));
    item("pivot where the plan wants it", pivot_off(lo, hi, size, longest, expect.pivot));

    // UVs and textures.
    let textured = model.is_textured();
    let pairs = if textured && !expect.shared_uvs { overlaps(model) } else { 0 };
    item(
        "UVs do not overlap",
        if pairs > 0 {
            vec![format!(
                "overlapping_uvs: {}{} pairs of triangles share a place in the texture; unwrap again, or say shared_uvs in the plan when mirrored or tiling parts are meant",
                pairs,
                if pairs >= MOST_PAIRS { " or more" } else { "" }
            )]
        } else {
            vec![]
        },
    );
    item(
        "textures are there",
        model
            .warnings
            .iter()
            .filter(|w| w.starts_with("texture ") || w.starts_with("image "))
            .map(|w| format!("missing_texture: {w}"))
            .collect(),
    );
    notes.extend(
        model
            .warnings
            .iter()
            .filter(|w| !w.starts_with("texture ") && !w.starts_with("image "))
            .cloned(),
    );

    // Budget.
    let triangles = model.stats.triangles as u64;
    // Four bytes a texel, and a third more for the smaller copies.
    let texture_bytes: u64 =
        model.textures.iter().map(|t| u64::from(t.width) * u64::from(t.height) * 16 / 3).sum();
    let texture_mb = texture_bytes as f64 / 1_048_576.0;
    let mut over = Vec::new();
    if triangles > expect.triangles {
        over.push(format!(
            "over_budget: {triangles} triangles, the budget is {}",
            expect.triangles
        ));
    }
    if expect.texture_mb.is_some_and(|mb| texture_mb > f64::from(mb)) {
        over.push(format!(
            "over_budget: {texture_mb:.1} MB of textures, the budget is {} MB",
            expect.texture_mb.unwrap_or_default()
        ));
    }
    item("inside its budget", over);

    let round = |x: f32| (f64::from(x) * 10_000.0).round() / 10_000.0;
    let facts = json!({
        "size_m": { "x": round(size[0]), "y_up": round(size[1]), "z": round(size[2]) },
        "lowest_m": round(lo[1]), "highest_m": round(hi[1]),
        "triangles": triangles, "vertices": model.stats.vertices, "meshes": model.meshes.len(),
        "parts": shape.as_ref().map(|s| s.parts),
        "materials": model.materials.iter().map(|m| m.name.as_str()).take(40).collect::<Vec<_>>(),
        "textures": model.textures.iter().map(|t| format!("{} x {}", t.width, t.height)).take(40).collect::<Vec<_>>(),
        "texture_mb": (texture_mb * 100.0).round() / 100.0,
        "bones": model.stats.bones,
        "bone_names": model.bones.iter().map(|b| b.name.as_str()).take(80).collect::<Vec<_>>(),
        "shapes": model.morph_channels.iter().map(|c| c.name.as_str()).take(80).collect::<Vec<_>>(),
        "clips": model.clips.iter().map(|c| c.name.as_str()).take(40).collect::<Vec<_>>(),
    });
    AssetCheck { file: shown.into(), passed: items.iter().all(|i| i.ok), items, notes, facts }
}

fn metres(v: [f32; 3]) -> String {
    format!("{:.2} x {:.2} x {:.2} m (x, up, z)", v[0], v[1], v[2])
}

fn wrong_scale(size: [f32; 3], longest: f32, want: Option<[f32; 3]>) -> Vec<String> {
    if let Some(w) = want {
        let off = (0..3).any(|k| (size[k] - w[k]).abs() > w[k].abs() * SIZE_SLACK + 0.01);
        return if off {
            vec![format!("wrong_scale: it is {}, the plan says {}", metres(size), metres(w))]
        } else {
            vec![]
        };
    }
    if (TOO_SMALL..=TOO_BIG).contains(&longest) {
        return vec![];
    }
    vec![format!(
        "wrong_scale: it is {}; a prop is between {TOO_SMALL} and {TOO_BIG} m (1 unit is 1 m). If this is meant, give its size_m in the plan",
        metres(size)
    )]
}

fn pivot_off(
    lo: [f32; 3],
    hi: [f32; 3],
    size: [f32; 3],
    longest: f32,
    pivot: Pivot,
) -> Vec<String> {
    let mut out = Vec::new();
    match pivot {
        Pivot::Any => {}
        Pivot::Base => {
            if lo[1].abs() > (longest * 0.02).max(0.002) {
                out.push(format!(
                    "pivot_off_ground: its lowest point is {:.3} m {} the origin; put the bottom at height 0",
                    lo[1].abs(),
                    if lo[1] > 0.0 { "above" } else { "below" }
                ));
            }
            let aside = [0, 2].into_iter().any(|k| {
                let slack = size[k] * 0.1 + 0.002;
                lo[k] > slack || hi[k] < -slack
            });
            if aside {
                out.push("pivot_aside: the origin is not under the model; centre it".into());
            }
        }
        Pivot::Center => {
            if (0..3).any(|k| ((lo[k] + hi[k]) / 2.0).abs() > longest * 0.05 + 0.002) {
                out.push("pivot_off_centre: the origin is not at the model's middle".into());
            }
        }
    }
    out
}

const MOST_PAIRS: usize = 1000;

/// Pairs of triangles that share a place in the same material's texture.
fn overlaps(model: &Model) -> usize {
    let mut by_material: HashMap<usize, Vec<UvTri>> = HashMap::new();
    for m in &model.meshes {
        let Some(material) = m.material else { continue };
        let textured =
            model.materials.get(material).is_some_and(|m| m.base_color_texture.is_some());
        if !textured || m.uvs.len() != m.positions.len() {
            continue;
        }
        let list = by_material.entry(material).or_default();
        for t in m.indices.as_chunks::<3>().0 {
            list.push(UvTri {
                face: bhippi_geom::FaceId(list.len() as u32),
                pos: t.map(|i| m.positions[i as usize]),
                uv: t.map(|i| m.uvs[i as usize]),
            });
        }
    }
    by_material.values().map(|t| overlapping_pairs(t, MOST_PAIRS)).sum::<usize>().min(MOST_PAIRS)
}

/// Every triangle of the model over points merged by place: what the shape
/// is, whatever seams and materials the file splits it into.
struct Soup<'a> {
    model: &'a Model,
    polys: Polys,
    /// First face of each mesh.
    starts: Vec<usize>,
}

/// What [`Soup::check`] found.
struct Shape {
    holes: Vec<String>,
    flipped: Vec<String>,
    /// What is turned over in a model of many parts, when it is next to
    /// nothing.
    crumbs: Option<String>,
    /// Edges of two faces that lie on each other.
    stacked: usize,
    /// Edges with more than two faces.
    crowded: usize,
    parts: usize,
}

/// The group of `i`, shortening the way there.
fn root(of: &mut [u32], mut i: u32) -> u32 {
    while of[i as usize] != i {
        of[i as usize] = of[of[i as usize] as usize];
        i = of[i as usize];
    }
    i
}

impl<'a> Soup<'a> {
    fn of(model: &'a Model, longest: f32) -> Option<Self> {
        if model.stats.triangles == 0 || model.stats.triangles > MOST_CHECKED {
            return None;
        }
        let mut polys = Polys::new();
        let mut starts = Vec::new();
        for m in &model.meshes {
            starts.push(polys.faces.len());
            let mut part = Polys::new();
            part.points = m.positions.iter().map(|p| p.map(f64::from)).collect();
            part.faces = m.indices.as_chunks::<3>().0.iter().map(|t| t.to_vec()).collect();
            part.weld(f64::from(longest) * 1e-6);
            polys.append(&part);
        }
        // Merged mesh by mesh first so face numbers still tell the mesh;
        // then across meshes, where only whole faces could be lost.
        let mut whole = polys.clone();
        whole.weld(f64::from(longest) * 1e-6);
        if whole.faces.len() == polys.faces.len() {
            polys = whole;
        }
        Some(Self { model, polys, starts })
    }

    fn mesh_of(&self, face: usize) -> &str {
        let i = self.starts.partition_point(|s| *s <= face).saturating_sub(1);
        self.model.meshes.get(i).map_or("", |m| m.name.as_str())
    }

    fn at(&self, i: u32) -> String {
        let p = self.polys.p(i);
        format!("({:.2}, {:.2}, {:.2})", p[0], p[1], p[2])
    }

    /// Where a face looks, and its area.
    fn look(&self, face: u32) -> (V3, f64) {
        let p = &self.polys;
        let f = &p.faces[face as usize];
        let (a, b, c) = (p.p(f[0]), p.p(f[1]), p.p(f[2]));
        let n = cross(sub(b, a), sub(c, a));
        (normalize(n), length(n) / 2.0)
    }

    fn check(&self) -> Shape {
        let p = &self.polys;
        // For each edge: faces running one way, the other way, and the first
        // and the last of them.
        let mut edges: HashMap<(u32, u32), (u32, u32, [u32; 2])> = HashMap::new();
        let mut part: Vec<u32> = (0..p.points.len() as u32).collect();
        for (fi, f) in p.faces.iter().enumerate() {
            for (i, &a) in f.iter().enumerate() {
                let b = f[(i + 1) % f.len()];
                let e = edges.entry((a.min(b), a.max(b))).or_insert((0, 0, [fi as u32; 2]));
                e.2[1] = fi as u32;
                if a < b {
                    e.0 += 1
                } else {
                    e.1 += 1
                }
                let (ra, rb) = (root(&mut part, a), root(&mut part, b));
                part[ra as usize] = rb;
            }
        }
        let mut list: Vec<_> = edges.into_iter().collect();
        list.sort_unstable();
        // Borders joined end to end are one hole.
        let mut border: Vec<u32> = (0..p.points.len() as u32).collect();
        let mut open_parts = std::collections::HashSet::new();
        let (mut crowded, mut stacked, mut turned) = (0, 0, Vec::new());
        let mut borders = Vec::new();
        for &((a, b), (one, other, [face, last])) in &list {
            match (one, other) {
                (1, 1) => {}
                (1, 0) | (0, 1) => {
                    let (ra, rb) = (root(&mut border, a), root(&mut border, b));
                    border[ra as usize] = rb;
                    open_parts.insert(root(&mut part, a));
                    borders.push((a, face));
                }
                (2, 0) | (0, 2) => {
                    open_parts.insert(root(&mut part, a));
                    let ((n, size), (m, other)) = (self.look(face), self.look(last));
                    if dot(n, m) > SAME_WAY {
                        stacked += 1;
                    } else {
                        turned.push((a, b, if size <= other { face } else { last }));
                    }
                }
                _ => crowded += 1,
            }
        }
        let mut holes: Vec<(usize, u32, u32)> = Vec::new();
        let mut hole_of: HashMap<u32, usize> = HashMap::new();
        for (a, face) in borders {
            let r = root(&mut border, a);
            let i = *hole_of.entry(r).or_insert(holes.len());
            match holes.get_mut(i) {
                Some(h) => h.0 += 1,
                None => holes.push((1, a, face)),
            }
        }
        // Closed parts with a negative volume are inside out, unless they
        // are the inner wall of a bigger part.
        let mut parts: HashMap<u32, (f64, [f64; 3], [f64; 3], usize)> = HashMap::new();
        for (fi, f) in p.faces.iter().enumerate() {
            let e = parts.entry(root(&mut part, f[0])).or_insert((
                0.0,
                [f64::MAX; 3],
                [f64::MIN; 3],
                fi,
            ));
            let q = [p.p(f[0]), p.p(f[1]), p.p(f[2])];
            e.0 += dot(q[0], cross(q[1], q[2])) / 6.0;
            for v in q {
                for k in 0..3 {
                    e.1[k] = e.1[k].min(v[k]);
                    e.2[k] = e.2[k].max(v[k]);
                }
            }
        }
        let (mut flipped, mut crumbs) = (Vec::new(), None);
        if let Some((a, b, face)) = turned.first() {
            let mut faces: Vec<u32> = turned.iter().map(|t| t.2).collect();
            faces.sort_unstable();
            faces.dedup();
            let area: f64 = faces.iter().map(|f| self.look(*f).1).sum();
            let whole: f64 = (0..p.faces.len() as u32).map(|f| self.look(f).1).sum();
            let at = format!(
                "in mesh \"{}\", first at the edge {} to {}",
                self.mesh_of(*face as usize),
                self.at(*a),
                self.at(*b)
            );
            if parts.len() >= MANY_PARTS && area <= whole * TURNED_SHARE {
                crumbs = Some(format!(
                    "{} small faces are turned over, {:.1} cm2 of {whole:.1} m2, {at}",
                    faces.len(),
                    area * 10_000.0
                ));
            } else {
                flipped.push(format!(
                    "flipped_face: {} neighbours face opposite ways {at}",
                    turned.len()
                ));
            }
        }
        let mut inside_out: Vec<(usize, String)> = parts
            .iter()
            .filter(|(id, (v, lo, hi, _))| {
                let size: f64 = (0..3).map(|k| hi[k] - lo[k]).product();
                *v < -size.abs() * 1e-6
                    && !open_parts.contains(id)
                    && !parts
                        .values()
                        .any(|o| o.0 > -*v && (0..3).all(|k| o.1[k] <= lo[k] && o.2[k] >= hi[k]))
            })
            .map(|(_, (_, _, _, fi))| {
                let at = self.at(p.faces[*fi][0]);
                (
                    *fi,
                    format!(
                        "flipped_face: a whole part is inside out in mesh \"{}\", at {at}",
                        self.mesh_of(*fi)
                    ),
                )
            })
            .collect();
        inside_out.sort();
        flipped.extend(inside_out.into_iter().map(|(_, s)| s).take(10));
        let count = holes.len();
        let mut holes: Vec<String> = holes
            .into_iter()
            .take(10)
            .map(|(n, a, face)| {
                format!(
                    "hole: {n} open edges in mesh \"{}\", at {}",
                    self.mesh_of(face as usize),
                    self.at(a)
                )
            })
            .collect();
        if count > 10 {
            holes.push(format!("hole: {} more", count - 10));
        }
        Shape { holes, flipped, crumbs, stacked, crowded, parts: parts.len() }
    }
}

/// The gate for a whole project: every model in `assets/models/`, against
/// what the plan says of it, and every model file the plan names.
pub fn project_assets(root: &Path, plan: &PlanFile) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut folders = vec![root.join("assets").join("models")];
    while let Some(dir) = folders.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() {
                folders.push(path);
            } else if bhippi_formats::is_model_file(&path)
                && let Ok(rel) = path.strip_prefix(root)
            {
                files.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    // A Blender file beside its `.glb` is what that was made from.
    files.retain(|f| {
        !f.strip_suffix(".blend").is_some_and(|stem| root.join(format!("{stem}.glb")).is_file())
    });
    files.sort();
    let mut problems = Vec::new();
    for c in &plan.content {
        if let Err(e) = crate::rounds::accepted(root, c) {
            problems.push(format!("{}: {}", c.name, e.message));
        }
        if let Some(f) = c.file.as_deref().filter(|f| !root.join(f).is_file()) {
            problems.push(format!("{f}: missing_asset: the plan's \"{}\" is not made yet", c.name));
        }
    }
    for f in files {
        let item = plan.content.iter().find(|c| c.file.as_deref() == Some(f.as_str()));
        match check_asset(&root.join(&f), &f, &Expect::of(item, plan)) {
            Ok(c) => problems
                .extend(c.items.iter().flat_map(|i| &i.problems).map(|p| format!("{f}: {p}"))),
            Err(e) => problems.push(format!("{f}: {}: {}", e.code, e.message)),
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use bhippi_formats::{Material, Mesh, Texture};

    /// A box standing on the origin, every face its own four corners, with
    /// each face's UVs in its own sixth of the texture.
    fn crate_model(size: [f32; 3]) -> Model {
        let mut m = Mesh { name: "crate".into(), material: Some(0), ..Default::default() };
        let faces = [
            [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
            [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
            [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]],
            [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
            [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]],
            [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
        ];
        for (i, f) in faces.iter().enumerate() {
            let at = m.positions.len() as u32;
            for (c, uv) in f.iter().zip([[0., 0.], [1., 0.], [1., 1.], [0., 1.]]) {
                m.positions.push([
                    (c[0] as f32 - 0.5) * size[0],
                    c[1] as f32 * size[1],
                    (c[2] as f32 - 0.5) * size[2],
                ]);
                let (col, row) = ((i % 3) as f32, (i / 3) as f32);
                m.uvs.push([(col + 0.05 + uv[0] * 0.9) / 3.0, (row + 0.05 + uv[1] * 0.9) / 2.0]);
            }
            m.indices.extend([0, 1, 2, 0, 2, 3].map(|k| at + k));
        }
        let mut model = Model {
            materials: vec![Material { base_color_texture: Some(0), ..Default::default() }],
            textures: vec![Texture { width: 64, height: 64, rgba: vec![255; 64 * 64 * 4] }],
            meshes: vec![m],
            ..Default::default()
        };
        model.stats.triangles = 12;
        model
    }

    fn codes(model: &Model, expect: &Expect) -> Vec<String> {
        check_model(model, "assets/models/crate.glb", expect)
            .items
            .iter()
            .flat_map(|i| &i.problems)
            .map(|p| p.split(':').next().unwrap_or("").to_string())
            .collect()
    }

    /// C18: each fault fails with its own name; the clean asset passes.
    #[test]
    fn every_fault_is_named_and_a_clean_asset_passes() {
        let plain = Expect::default();
        let good = crate_model([1.0, 1.0, 1.0]);
        let c = check_model(&good, "assets/models/crate.glb", &plain);
        assert!(c.passed, "{:?}", c.items);
        assert_eq!((c.facts["parts"].as_u64(), c.notes.len()), (Some(1), 0));

        let mut hole = good.clone();
        hole.meshes[0].indices.drain(6..12);
        let c = check_model(&hole, "x.glb", &plain);
        assert!(!c.passed);
        let said = &c.items[0].problems;
        assert!(said[0].starts_with("hole: 4 open edges in mesh \"crate\""), "{said:?}");
        assert!(codes(&hole, &Expect { open: true, ..Expect::default() }).is_empty());

        let mut face = good.clone();
        face.meshes[0].indices[0..6].reverse();
        assert_eq!(codes(&face, &plain), ["flipped_face"]);
        let mut inside_out = good.clone();
        inside_out.meshes[0].indices.reverse();
        assert_eq!(codes(&inside_out, &plain), ["flipped_face"]);

        // The 100 m chair, without and with a size in the plan.
        assert_eq!(codes(&crate_model([60.0, 100.0, 60.0]), &plain), ["wrong_scale"]);
        let chair = Expect { size_m: Some([0.5, 0.9, 0.5]), ..Expect::default() };
        assert_eq!(codes(&good, &chair), ["wrong_scale"]);
        assert!(codes(&crate_model([0.52, 0.95, 0.5]), &chair).is_empty());

        let mut up = good.clone();
        up.meshes[0].positions.iter_mut().for_each(|p| p[1] += 0.5);
        assert_eq!(codes(&up, &plain), ["pivot_off_ground"]);
        assert!(codes(&up, &Expect { pivot: Pivot::Any, ..Expect::default() }).is_empty());
        let mut aside = good.clone();
        aside.meshes[0].positions.iter_mut().for_each(|p| p[0] += 5.0);
        assert_eq!(codes(&aside, &plain), ["pivot_aside"]);

        let mut uvs = good.clone();
        let first: Vec<_> = uvs.meshes[0].uvs[0..4].to_vec();
        uvs.meshes[0].uvs[4..8].copy_from_slice(&first);
        assert_eq!(codes(&uvs, &plain), ["overlapping_uvs"]);
        assert!(codes(&uvs, &Expect { shared_uvs: true, ..Expect::default() }).is_empty());

        let mut missing = good.clone();
        missing.warnings.push("texture not found: wood.png".into());
        assert_eq!(codes(&missing, &plain), ["missing_texture"]);

        assert_eq!(codes(&good, &Expect { triangles: 10, ..Expect::default() }), ["over_budget"]);
        let mut heavy = good.clone();
        heavy.textures[0] = Texture { width: 1024, height: 1024, rgba: Vec::new() };
        let small = Expect { texture_mb: Some(2), ..Expect::default() };
        assert_eq!(codes(&heavy, &small), ["over_budget"]);
        assert!(codes(&good, &small).is_empty());

        // A crate split by material into two meshes is still one closed shape.
        let mut split = good.clone();
        let mut lid = split.meshes[0].clone();
        lid.indices.drain(..24);
        split.meshes[0].indices.truncate(24);
        split.meshes.push(lid);
        assert!(codes(&split, &plain).is_empty());
        // Nothing to draw is a fault too.
        assert_eq!(codes(&Model::default(), &plain)[0], "nothing_drawn");
    }

    /// G3.48f: faces that lie on each other are not turned over, and a machine
    /// of hundreds of parts is not refused for a crumb; what is seen is.
    #[test]
    fn a_machine_may_have_crumbs_but_no_turned_face() {
        let open = Expect { open: true, pivot: Pivot::Any, ..Expect::default() };
        let mut sheet = crate_model([1.0, 1.0, 1.0]);
        sheet.meshes[0].indices.truncate(6);
        let twice = sheet.meshes[0].indices.clone();
        sheet.meshes[0].indices.extend(&twice);
        let c = check_model(&sheet, "x.glb", &open);
        assert!(!c.items.iter().any(|i| i.check == "every face points out" && !i.ok));
        assert!(c.notes.iter().any(|n| n.contains("lie on each other")), "{:?}", c.notes);

        // Crates of one metre in rows, each one's first face turned as asked.
        let rows = |parts: usize, small: usize, big: usize| {
            let mut model = crate_model([1.0, 1.0, 1.0]);
            let one = std::mem::take(&mut model.meshes[0]);
            let whole = &mut model.meshes[0];
            for i in 0..parts {
                let (at, size) =
                    (whole.positions.len() as u32, if i < small { 0.05 } else { 1.0_f32 });
                let place = [(i % 20) as f32 * 2.0, 0.0, (i / 20) as f32 * 2.0];
                whole.positions.extend(
                    one.positions.iter().map(|p| [0, 1, 2].map(|k| p[k] * size + place[k])),
                );
                let mut faces = one.indices.clone();
                if i < small + big {
                    faces[0..6].reverse();
                }
                whole.indices.extend(faces.iter().map(|k| at + k));
            }
            model.stats.triangles = parts * 12;
            check_model(&model, "x.glb", &open)
        };
        let turned = |c: &AssetCheck| c.items[1].problems.first().cloned().unwrap_or_default();
        let machine = rows(300, 3, 0);
        assert_eq!(turned(&machine), "", "{:?}", machine.notes);
        assert!(machine.notes.iter().any(|n| n.contains("small faces are turned over")));
        assert!(turned(&rows(300, 0, 5)).starts_with("flipped_face"), "a face that is seen");
        assert!(turned(&rows(20, 3, 0)).starts_with("flipped_face"), "a thing of a few parts");
    }
}
