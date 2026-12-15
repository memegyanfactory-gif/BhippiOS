//! The active scene of a `.blend` file as a [`Model`]: what its view shows,
//! placed, skinned and with its animation.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::rc::Rc;

use super::action::{self, Curve};
use super::file::{BlendFile, Item};
use super::material::Materials;
use super::mesh::{Piece, Source};
use crate::model::{
    self, Bone, Clip, IDENTITY, Mesh, Model, Morph, MorphChannel, MorphShape, Skin, Track,
    WeightTrack,
};
use crate::pose;

type M4 = [[f32; 4]; 4];

/// Collections may stand in collections; this deep and no deeper.
const MAX_DEPTH: usize = 12;
/// Objects shown, copies included.
const MAX_PLACED: usize = 50_000;
/// Keys one clip may be sampled to.
const MAX_FRAMES: usize = 20_000;
const MAX_CLIPS: usize = 200;

const MESH: i64 = 1;
const ARMATURE: i64 = 25;
const PARENT_ARMATURE: i64 = 4;
const PARENT_BONE: i64 = 7;

pub fn read(file: &BlendFile, folder: &Path) -> Model {
    let mut scene = Scene::new(file);
    let placed = scene.shown();
    let mut model = Model { root: scene.root(), ..Model::default() };
    let plays = scene.plays(&placed);
    scene.add_nodes(&mut model, &placed);
    let mut materials = Materials::new(folder);
    scene.add_meshes(&mut model, &mut materials, &placed);
    for play in &plays {
        let clip = scene.clip(play);
        if !(clip.tracks.is_empty() && clip.weights.is_empty()) {
            model.clips.push(clip);
        }
    }
    for note in std::mem::take(&mut materials.notes) {
        scene.note("parts of materials", note);
    }
    model.warnings = scene.warnings();
    model
}

/// Location, rotation and scale as an object or pose bone stores them.
#[derive(Debug, Clone)]
struct Transform {
    location: [f32; 3],
    euler: [f32; 3],
    /// w, x, y, z.
    quaternion: [f32; 4],
    /// Angle, then the axis.
    axis_angle: [f32; 4],
    scale: [f32; 3],
    /// 0: quaternion, -1: axis and angle, else an order of Euler angles.
    mode: i64,
    delta_location: [f32; 3],
    delta_euler: [f32; 3],
    delta_quaternion: [f32; 4],
    delta_scale: [f32; 3],
}

impl Transform {
    /// `bone`: pose bones name their angles differently.
    fn read(item: &Item, bone: bool) -> Self {
        let axis: [f32; 3] = item.f32s("rotAxis").unwrap_or([0.0, 1.0, 0.0]);
        Self {
            location: item.f32s("loc").unwrap_or_default(),
            euler: item.f32s(if bone { "eul" } else { "rot" }).unwrap_or_default(),
            quaternion: item.f32s("quat").unwrap_or([1.0, 0.0, 0.0, 0.0]),
            axis_angle: [item.f32("rotAngle").unwrap_or(0.0), axis[0], axis[1], axis[2]],
            scale: item.f32s("size").unwrap_or([1.0; 3]),
            mode: item.int("rotmode"),
            delta_location: item.f32s("dloc").unwrap_or_default(),
            delta_euler: item.f32s("drot").unwrap_or_default(),
            delta_quaternion: item.f32s("dquat").unwrap_or([1.0, 0.0, 0.0, 0.0]),
            delta_scale: item.f32s("dscale").unwrap_or([1.0; 3]),
        }
    }

    fn set(&mut self, property: &str, index: usize, value: f32) {
        let list: &mut [f32] = match property {
            "location" => &mut self.location,
            "rotation_euler" => &mut self.euler,
            "rotation_quaternion" => &mut self.quaternion,
            "rotation_axis_angle" => &mut self.axis_angle,
            "scale" => &mut self.scale,
            "delta_location" => &mut self.delta_location,
            "delta_rotation_euler" => &mut self.delta_euler,
            "delta_rotation_quaternion" => &mut self.delta_quaternion,
            "delta_scale" => &mut self.delta_scale,
            _ => return,
        };
        if let Some(slot) = list.get_mut(index) {
            *slot = value;
        }
    }

    fn matrix(&self) -> M4 {
        let rotation = match self.mode {
            0 => pose::mul_quat(xyzw(self.delta_quaternion), xyzw(self.quaternion)),
            -1 => {
                let [angle, x, y, z] = self.axis_angle;
                let len = (x * x + y * y + z * z).sqrt();
                let (sin, cos) = (angle / 2.0).sin_cos();
                let k = if len > 0.0 { sin / len } else { 0.0 };
                [x * k, y * k, z * k, if len > 0.0 { cos } else { 1.0 }]
            }
            order => from_euler(add(self.euler, self.delta_euler), order),
        };
        let scale = std::array::from_fn(|i| self.scale[i] * self.delta_scale[i]);
        pose::trs(add(self.location, self.delta_location), rotation, scale)
    }
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// A quaternion of length one, x first as the model has them.
fn xyzw(q: [f32; 4]) -> [f32; 4] {
    let len = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if len > 0.0 { [q[1] / len, q[2] / len, q[3] / len, q[0] / len] } else { [0.0, 0.0, 0.0, 1.0] }
}

/// Turned about the axes one after another, in Blender's numbered orders.
fn from_euler(angles: [f32; 3], order: i64) -> [f32; 4] {
    let axes = match order {
        2 => [0, 2, 1],
        3 => [1, 0, 2],
        4 => [1, 2, 0],
        5 => [2, 0, 1],
        6 => [2, 1, 0],
        _ => [0, 1, 2],
    };
    axes.iter().fold([0.0, 0.0, 0.0, 1.0], |q, &axis| {
        let (sin, cos) = (angles[axis] / 2.0).sin_cos();
        let mut turn = [0.0, 0.0, 0.0, cos];
        turn[axis] = sin;
        pose::mul_quat(turn, q)
    })
}

/// The inverse of a transform; a squashed one gives the identity.
fn inverse(m: &M4) -> M4 {
    let a: [[f64; 3]; 3] = std::array::from_fn(|c| std::array::from_fn(|r| m[c][r].into()));
    let cofactor = |c: usize, r: usize| {
        let (c1, c2, r1, r2) = ((c + 1) % 3, (c + 2) % 3, (r + 1) % 3, (r + 2) % 3);
        a[c1][r1] * a[c2][r2] - a[c1][r2] * a[c2][r1]
    };
    let det: f64 = (0..3).map(|r| a[0][r] * cofactor(0, r)).sum();
    if det == 0.0 || !det.is_finite() {
        return IDENTITY;
    }
    let t = [m[3][0], m[3][1], m[3][2]].map(f64::from);
    let turn = |c: usize, r: usize| cofactor(r, c) / det;
    let cell = |c: usize, r: usize| match (c, r) {
        (3, 3) => 1.0,
        (_, 3) => 0.0,
        (3, r) => -(0..3).map(|c| turn(c, r) * t[c]).sum::<f64>() as f32,
        (c, r) => turn(c, r) as f32,
    };
    std::array::from_fn(|c| std::array::from_fn(|r| cell(c, r)))
}

/// How a transform turns normals (not yet of length one; keeps their side).
fn turn_normal(m: &M4, n: [f32; 3]) -> [f32; 3] {
    let c = |i: usize, j: usize| {
        let (a, b, d, e) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        m[a][d] * m[b][e] - m[a][e] * m[b][d]
    };
    let side = if mirrored(m) { -1.0 } else { 1.0 };
    let v: [f32; 3] = std::array::from_fn(|j| side * (0..3).map(|i| n[i] * c(i, j)).sum::<f32>());
    let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if len > 0.0 && len.is_finite() { v.map(|x| x / len) } else { [0.0, 1.0, 0.0] }
}

fn mirrored(m: &M4) -> bool {
    let cross = |a: [f32; 4], b: [f32; 4]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let n = cross(m[0], m[1]);
    n[0] * m[2][0] + n[1] * m[2][1] + n[2] * m[2][2] < 0.0
}

/// A bone of an armature object, posed as the file was saved.
struct PoseBone {
    name: String,
    parent: Option<usize>,
    /// At rest, in the armature's space.
    rest: M4,
    length: f32,
    posed: M4,
    channel: Option<Transform>,
    deforms: bool,
    constrained: bool,
    /// Does not simply follow its parent's turning and scaling.
    own_way: bool,
}

/// One object shown, or a copy of it (`outer` then places the original).
#[derive(Clone, Copy)]
struct Placed {
    object: usize,
    outer: Option<M4>,
}

/// Actions that run together as one clip.
struct Play {
    name: String,
    /// Object and the curves that move it or its bones.
    objects: Vec<(usize, Vec<Curve>)>,
    /// Shape keys' address and the curves of their values.
    keys: Vec<(u64, Vec<Curve>)>,
}

struct Scene<'a> {
    file: &'a BlendFile,
    scene: Option<Item<'a>>,
    objects: Vec<Item<'a>>,
    names: Vec<String>,
    index: HashMap<u64, usize>,
    worlds: Vec<Option<M4>>,
    armatures: HashMap<usize, Vec<PoseBone>>,
    /// Object → its bone in the model; and (armature, bone number) → the same.
    nodes: HashMap<usize, usize>,
    bone_nodes: HashMap<(usize, usize), usize>,
    /// What animation moves, directly: objects, and armatures' bones.
    moved: BTreeSet<usize>,
    posed: BTreeSet<usize>,
    /// Shape keys' address → name and channel of each.
    channels: HashMap<u64, Vec<(String, usize)>>,
    notes: BTreeMap<&'static str, BTreeSet<String>>,
}

impl<'a> Scene<'a> {
    fn new(file: &'a BlendFile) -> Self {
        let objects: Vec<_> = file.ids(b"OB").collect();
        let index = objects.iter().enumerate().map(|(i, o)| (o.address(), i)).collect();
        let current = file.first(b"GLOB").and_then(|g| g.follow("curscene")?.first());
        let mut out = Self {
            file,
            scene: current.or_else(|| file.ids(b"SC").next()),
            names: objects.iter().map(Item::id_name).collect(),
            worlds: vec![None; objects.len()],
            objects,
            index,
            armatures: HashMap::new(),
            nodes: HashMap::new(),
            bone_nodes: HashMap::new(),
            moved: BTreeSet::new(),
            posed: BTreeSet::new(),
            channels: HashMap::new(),
            notes: BTreeMap::new(),
        };
        for i in 0..out.objects.len() {
            if out.objects[i].int("type") == ARMATURE {
                let bones = read_bones(&out.objects[i]);
                out.armatures.insert(i, bones);
            }
        }
        for library in file.ids(b"LI") {
            let name = library.text("name");
            out.note("data linked from other files", name.trim_start_matches("//").to_string());
        }
        out
    }

    fn note(&mut self, kind: &'static str, what: impl Into<String>) {
        self.notes.entry(kind).or_default().insert(what.into());
    }

    fn warnings(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for (kind, what) in std::mem::take(&mut self.notes) {
            let list: Vec<_> = what.iter().take(4).cloned().collect();
            let more = match what.len().saturating_sub(4) {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            out.push(format!("not reproduced: {kind} ({}{more})", list.join(", ")));
        }
        out
    }

    /// Blender's Z up to the model's Y up, in metres.
    fn root(&self) -> M4 {
        let unit = self.scene.and_then(|s| s.sub("unit"));
        let scale = unit.filter(|u| u.int("system") != 0).and_then(|u| u.f32("scale_length"));
        let s = scale.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(1.0);
        [[s, 0.0, 0.0, 0.0], [0.0, 0.0, -s, 0.0], [0.0, s, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
    }

    fn pointed(&self, item: &Item, field: &str) -> Option<usize> {
        self.index.get(&item.pointer(field)).copied()
    }

    // ---- What is shown ----

    /// The objects the scene's view shows, copies by collection included.
    fn shown(&mut self) -> Vec<Placed> {
        let mut list = Vec::new();
        if let Some(scene) = self.scene {
            let layers = scene.list("view_layers");
            let current =
                self.file.first(b"GLOB").and_then(|g| g.follow("cur_view_layer")?.first());
            let layer = current
                .filter(|c| layers.iter().any(|l| l.address() == c.address()))
                .or_else(|| layers.first().copied());
            if let Some(layer) = layer {
                // In the view, and not hidden with H.
                const ENABLED: i64 = 1 << 1;
                const HIDDEN: i64 = 1 << 5;
                for base in layer.list("object_bases") {
                    let flag = base.int("flag");
                    if flag & ENABLED != 0 && flag & HIDDEN == 0 {
                        list.extend(self.pointed(&base, "object"));
                    }
                }
            } else {
                // Before 2.80: twenty layers, as bits.
                let on = scene.int("lay");
                for base in scene.list("base") {
                    if let Some(i) = self.pointed(&base, "object")
                        && base.int("lay") & on != 0
                        && self.objects[i].int("restrictflag") & 1 == 0
                    {
                        list.push(i);
                    }
                }
            }
        }
        if self.scene.is_none() {
            // A file of parts: everything in it.
            list = (0..self.objects.len()).collect();
        }
        let mut out = Vec::new();
        for object in list {
            self.place(object, None, 0, &mut out);
        }
        out
    }

    fn place(&mut self, object: usize, outer: Option<M4>, depth: usize, out: &mut Vec<Placed>) {
        if out.len() >= MAX_PLACED {
            self.note("copies of objects", format!("after the first {MAX_PLACED}"));
            return;
        }
        out.push(Placed { object, outer });
        const FROM_VERTS: i64 = 1 << 4;
        const FROM_COLLECTION: i64 = 1 << 8;
        const FROM_FACES: i64 = 1 << 9;
        let item = self.objects[object];
        let flag = item.int("transflag");
        if flag & (FROM_VERTS | FROM_FACES) != 0 {
            self.note("copies on vertices or faces", self.names[object].clone());
        }
        let Some(group) = item.follow("dup_group").and_then(|g| g.first()) else { return };
        if flag & FROM_COLLECTION == 0 {
            return;
        }
        if depth >= MAX_DEPTH {
            self.note("collections inside each other", self.names[object].clone());
            return;
        }
        let offset: [f32; 3] = group.f32s("dupli_ofs").unwrap_or_default();
        let mut here = self.world(object);
        here[3] = {
            let p = model::transform_point(&here, offset.map(|v| -v));
            [p[0], p[1], p[2], 1.0]
        };
        if let Some(outer) = outer {
            here = model::mul(&outer, &here);
        }
        for member in self.members(group) {
            self.place(member, Some(here), depth + 1, out);
        }
    }

    /// The visible objects of a collection and the collections in it.
    fn members(&self, collection: Item<'a>) -> Vec<usize> {
        const HIDE: i64 = 1 << 1;
        let (mut out, mut queue, mut seen) = (Vec::new(), vec![collection], BTreeSet::new());
        while let Some(c) = queue.pop() {
            if !seen.insert(c.address()) {
                continue;
            }
            for member in c.list("gobject") {
                let object = self.pointed(&member, "ob");
                out.extend(object.filter(|i| self.objects[*i].int("restrictflag") & 1 == 0));
            }
            let children = c.list("children");
            let children = children.iter().filter_map(|c| c.follow("collection")?.first());
            queue.extend(children.filter(|c| c.int("flag") & HIDE == 0));
        }
        out
    }

    // ---- Where things are ----

    fn world(&mut self, object: usize) -> M4 {
        // Parents first, so a long chain needs no deep recursion.
        let mut chain = vec![object];
        while let Some(p) = chain.last().and_then(|o| self.pointed(&self.objects[*o], "parent")) {
            if self.worlds[p].is_some() || chain.contains(&p) {
                break;
            }
            chain.push(p);
        }
        for i in chain.into_iter().rev() {
            if self.worlds[i].is_some() {
                continue;
            }
            let item = self.objects[i];
            let computed =
                model::mul(&self.parent_space(i), &Transform::read(&item, false).matrix());
            let mut world = computed;
            if self.placed_by_more(i) {
                // Files before 4.1 keep where Blender had put it.
                match item.matrix("obmat") {
                    Some(stored) => world = stored,
                    None => self.note(
                        "constraints, drivers and paths that place objects",
                        self.names[i].clone(),
                    ),
                }
            }
            if !world.iter().flatten().all(|v| v.is_finite()) {
                world = IDENTITY;
            }
            self.worlds[i] = Some(world);
        }
        self.worlds[object].unwrap_or(IDENTITY)
    }

    /// Whether more than its own values and its parent place an object.
    fn placed_by_more(&self, object: usize) -> bool {
        const CURVE: i64 = 2;
        let item = self.objects[object];
        let parent = self.pointed(&item, "parent").map(|p| self.objects[p]);
        let on_vertices = matches!(item.int("partype") & 15, 5 | 6);
        // A curve may carry its children along.
        let on_curve = parent.is_some_and(|p| {
            const FOLLOW: i64 = 1 << 4;
            let curve = p.follow("data").and_then(|d| d.first());
            p.int("type") == CURVE && curve.is_some_and(|c| c.int("flag") & FOLLOW != 0)
        });
        let drivers = item.follow("adt").and_then(|a| a.first()).map(|a| a.list("drivers"));
        let driven = drivers.into_iter().flatten().any(|d| {
            let path = d.text("rna_path");
            ["location", "rotation_", "scale", "delta_"].iter().any(|p| path.starts_with(p))
        });
        !item.list("constraints").is_empty()
            || parent.is_some() && (on_vertices || on_curve)
            || driven
    }

    /// The space an object's own location, rotation and scale are in.
    fn parent_space(&mut self, object: usize) -> M4 {
        let item = self.objects[object];
        let Some(parent) = self.pointed(&item, "parent") else { return IDENTITY };
        let mut space = self.worlds[parent].unwrap_or(IDENTITY);
        if let Some((_, tip)) = self.parent_bone(object) {
            space = model::mul(&space, &tip);
        }
        model::mul(&space, &item.matrix("parentinv").unwrap_or(IDENTITY))
    }

    /// The bone an object hangs on: its number, and its tip in armature space.
    fn parent_bone(&self, object: usize) -> Option<(usize, M4)> {
        let item = self.objects[object];
        if item.int("partype") & 15 != PARENT_BONE {
            return None;
        }
        let bones = self.armatures.get(&self.pointed(&item, "parent")?)?;
        let name = item.text("parsubstr");
        let i = bones.iter().position(|b| b.name == name)?;
        let mut tip = IDENTITY;
        tip[3][1] = bones[i].length;
        Some((i, model::mul(&bones[i].posed, &tip)))
    }

    // ---- Animation ----

    fn curves_of(&mut self, item: &Item<'a>, name: &str) -> Option<(String, Vec<Curve>)> {
        let data = item.follow("adt")?.first()?;
        if !data.list("drivers").is_empty() {
            self.note("drivers", name.to_string());
        }
        let Some(action) = data.follow("action").and_then(|a| a.first()) else {
            if data.list("nla_tracks").iter().any(|t| !t.list("strips").is_empty()) {
                self.note("mixed animation strips (NLA)", name.to_string());
            }
            return None;
        };
        let curves = action::curves(&action, data.int("slot_handle"));
        if curves.iter().any(|c| c.simplified) {
            self.note("curve modifiers and easing", action.id_name());
        }
        (!curves.is_empty()).then(|| (action.id_name(), curves))
    }

    /// What plays: all active actions together, then each other action that
    /// fits an armature.
    fn plays(&mut self, placed: &[Placed]) -> Vec<Play> {
        // An object moves with all its ancestors, shown or not.
        let mut involved = BTreeSet::new();
        for p in placed {
            let mut next = Some(p.object);
            while let Some(i) = next.filter(|i| involved.insert(*i)) {
                next = self.pointed(&self.objects[i], "parent");
            }
            involved.extend(self.deformer(p.object));
        }
        let mut main = Play { name: String::new(), objects: Vec::new(), keys: Vec::new() };
        let mut names = BTreeSet::new();
        let mut used = BTreeSet::new();
        let mut seen_keys = BTreeSet::new();
        for &i in &involved {
            let item = self.objects[i];
            let name = self.names[i].clone();
            if let Some((action, curves)) = self.curves_of(&item, &name) {
                names.insert(action.clone());
                used.insert(action);
                self.mark(i, &curves);
                main.objects.push((i, curves));
            }
            let key = item.follow("data").and_then(|d| d.first()?.follow("key")?.first());
            if let Some(key) = key.filter(|k| seen_keys.insert(k.address()))
                && let Some((action, curves)) = self.curves_of(&key, &name)
            {
                names.insert(action);
                main.keys.push((key.address(), curves));
            }
        }
        main.name = match names.len() {
            1 => names.pop_first().unwrap_or_default(),
            _ => self.scene.map_or("Scene".into(), |s| s.id_name()),
        };
        let mut out = vec![main];
        let armatures: Vec<usize> =
            involved.iter().copied().filter(|i| self.armatures.contains_key(i)).collect();
        for action in self.file.ids(b"AC") {
            let name = action.id_name();
            if armatures.is_empty() || used.contains(&name) {
                continue;
            }
            for slot in action::slots(&action) {
                let curves = action::curves(&action, slot);
                let bones: BTreeSet<String> = curves
                    .iter()
                    .filter_map(|c| Some(action::named(&c.path, "pose.bones")?.0))
                    .collect();
                // The armature that has most of the bones it names.
                let fits = |i: &usize| {
                    self.armatures[i].iter().filter(|b| bones.contains(&b.name)).count()
                };
                let Some(best) = armatures.iter().copied().max_by_key(fits) else { continue };
                if fits(&best) * 2 <= bones.len() {
                    continue;
                }
                if out.len() >= MAX_CLIPS {
                    self.note("actions", format!("after the first {MAX_CLIPS}"));
                    return out;
                }
                self.mark(best, &curves);
                let objects = vec![(best, curves)];
                out.push(Play { name: name.clone(), objects, keys: Vec::new() });
            }
        }
        out
    }

    fn mark(&mut self, object: usize, curves: &[Curve]) {
        if curves.iter().any(|c| c.path.starts_with("pose.bones")) {
            self.posed.insert(object);
        }
        let own = ["location", "rotation_", "scale", "delta_"];
        if curves.iter().any(|c| own.iter().any(|p| c.path.starts_with(p))) {
            self.moved.insert(object);
        }
    }

    /// Whether animation moves an object, itself or through what it hangs on.
    fn moves(&self, object: usize) -> bool {
        let (mut next, mut steps) = (Some(object), 0);
        while let Some(i) = next {
            let parent = self.pointed(&self.objects[i], "parent");
            let on_bone = self.parent_bone(i).is_some();
            if self.moved.contains(&i) || on_bone && parent.is_some_and(|p| self.posed.contains(&p))
            {
                return true;
            }
            steps += 1;
            next = parent.filter(|_| steps <= self.objects.len());
        }
        false
    }

    // ---- Bones ----

    /// Model bones for every armature in use and every object that moves.
    fn add_nodes(&mut self, model: &mut Model, placed: &[Placed]) {
        for p in placed {
            let deformer = self.deformer(p.object);
            let i = p.object;
            if let Some(armature) = deformer {
                self.add_node(model, armature);
            }
            if self.armatures.contains_key(&i) || p.outer.is_none() && self.moves(i) {
                self.add_node(model, i);
            }
        }
        model.joint_count = model.bones.iter().filter(|b| b.joint).count();
    }

    fn add_node(&mut self, model: &mut Model, object: usize) {
        // Ancestors that move come first.
        let mut chain = vec![object];
        while let Some(p) = chain.last().and_then(|o| self.pointed(&self.objects[*o], "parent")) {
            if self.nodes.contains_key(&p) || chain.contains(&p) {
                break;
            }
            let needed = self.moves(p) || self.parent_bone(chain[chain.len() - 1]).is_some();
            if !needed {
                break;
            }
            chain.push(p);
        }
        for i in chain.into_iter().rev() {
            if self.nodes.contains_key(&i) {
                continue;
            }
            let world = self.world(i);
            let parent = self.node_above(i);
            let above = parent.map_or(IDENTITY, |p| bone_world(model, p));
            let node = model.bones.len();
            model.bones.push(Bone {
                name: self.names[i].clone(),
                parent,
                rest: model::mul(&inverse(&above), &world),
                inherit: true,
                joint: false,
            });
            self.nodes.insert(i, node);
            let Some(bones) = self.armatures.get(&i) else { continue };
            for (k, bone) in bones.iter().enumerate() {
                let above = bone.parent.map_or(IDENTITY, |p| bones[p].posed);
                self.bone_nodes.insert((i, k), model.bones.len());
                model.bones.push(Bone {
                    name: bone.name.clone(),
                    parent: Some(bone.parent.map_or(node, |p| self.bone_nodes[&(i, p)])),
                    rest: model::mul(&inverse(&above), &bone.posed),
                    inherit: true,
                    joint: true,
                });
            }
        }
    }

    /// The model bone an object's node hangs on, if what it hangs on has one.
    fn node_above(&self, object: usize) -> Option<usize> {
        let parent = self.pointed(&self.objects[object], "parent")?;
        match self.parent_bone(object) {
            Some((bone, _)) => self.bone_nodes.get(&(parent, bone)).copied(),
            None => self.nodes.get(&parent).copied(),
        }
    }

    // ---- Meshes ----

    /// The armature that deforms an object.
    fn deformer(&self, object: usize) -> Option<usize> {
        let item = self.objects[object];
        if item.int("type") != MESH {
            return None;
        }
        let modifiers = item.list("modifiers");
        let by_modifier = modifiers
            .iter()
            .filter(|m| m.type_name() == "ArmatureModifierData" && enabled(m))
            .find_map(|m| self.pointed(m, "object"));
        let by_parent = || {
            let parent = self.pointed(&item, "parent")?;
            (item.int("partype") & 15 == PARENT_ARMATURE).then_some(parent)
        };
        by_modifier.or_else(by_parent).filter(|a| self.armatures.contains_key(a))
    }

    fn add_meshes(&mut self, model: &mut Model, materials: &mut Materials, placed: &[Placed]) {
        type Read = Option<(Rc<Source>, Rc<Vec<Piece>>)>;
        let mut sources: HashMap<u64, Read> = HashMap::new();
        let worlds = pose::bone_worlds(model, None, 0.0);
        for p in placed {
            let item = self.objects[p.object];
            let name = self.names[p.object].clone();
            let Some(data) = item.follow("data").and_then(|d| d.first()) else { continue };
            match item.int("type") {
                MESH if data.type_name() == "Mesh" => {}
                2..=5 | 22 | 26..=29 => {
                    self.note("curves, text, metaballs and other shapes that are not meshes", name);
                    continue;
                }
                10..=13 => {
                    self.note("lights, cameras, speakers and probes", name);
                    continue;
                }
                _ => continue,
            }
            let read = sources.entry(data.address()).or_insert_with(|| {
                let source = Source::read(&data, self.file.version)?;
                let pieces = source.pieces();
                Some((Rc::new(source), Rc::new(pieces)))
            });
            let Some((source, pieces)) = read.clone() else {
                self.note("meshes that cannot be read", name);
                continue;
            };
            self.note_mesh(&item, &name, &source);
            let (faces, quads) = source.face_count();
            model.source_faces += faces;
            model.source_quads += quads;
            let morphs = self.channels_of(model, &data);
            let mut place = self.world(p.object);
            if let Some(outer) = p.outer {
                place = model::mul(&outer, &place);
            }
            for piece in pieces.iter() {
                let material = self.slot(&item, &data, piece.material);
                let mut mesh = self.mesh(model, p, &place, &source, piece);
                mesh.name.clone_from(&name);
                mesh.material = material.map(|m| materials.get(model, &m));
                mesh.morphs = self.morphs(&morphs, &data, &source, piece, &mesh, &place, model);
                if let Some((positions, normals)) = pose::skin_mesh(&mesh, &worlds) {
                    (mesh.positions, mesh.normals) = (positions, normals);
                }
                model.meshes.push(mesh);
            }
        }
    }

    fn note_mesh(&mut self, item: &Item, name: &str, source: &Source) {
        for m in item.list("modifiers").iter().filter(|m| enabled(m)) {
            let kind = m.type_name().trim_end_matches("ModifierData");
            if kind != "Armature" {
                let kind = match kind {
                    "Nodes" => "Geometry Nodes",
                    "Subsurf" => "Subdivision",
                    kind => kind,
                };
                self.note("modifiers", format!("{kind} on {name}"));
            }
        }
        if !item.list("particlesystem").is_empty() {
            self.note("particles and hair", name);
        }
        if source.packed_normals {
            self.note("custom normals", name);
        }
        if source.more_uvs {
            self.note("UV maps beyond the one used for rendering", name);
        }
        if source.colours {
            self.note("vertex colours", name);
        }
        if source.bad_faces > 0 {
            self.note("faces that name missing vertices", name);
        }
    }

    /// The material in a slot: the object's own, or its mesh's.
    fn slot(&self, object: &Item<'a>, data: &Item<'a>, slot: usize) -> Option<Item<'a>> {
        let own =
            object.follow("matbits").is_some_and(|b| b.bytes.get(slot).is_some_and(|b| *b != 0));
        let list = if own { object.follow_list("mat") } else { data.follow_list("mat") };
        let found = list.get(slot).or(list.first()).copied().flatten();
        found.filter(|m| m.type_name() == "Material")
    }

    /// One piece, placed; with a skin when bones or animation move it.
    fn mesh(&self, model: &Model, p: &Placed, place: &M4, source: &Source, piece: &Piece) -> Mesh {
        let world = model::mul(&model.root, place);
        let mut mesh = Mesh {
            positions: piece.positions.iter().map(|v| model::transform_point(&world, *v)).collect(),
            normals: piece.normals.iter().map(|n| turn_normal(&world, *n)).collect(),
            uvs: piece.uvs.clone(),
            indices: piece.indices.clone(),
            ..Mesh::default()
        };
        if mirrored(place) {
            mesh.indices.as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(1, 2));
        }
        if let Some(skin) = self.skin(p, place, source, piece) {
            mesh.skin = Some(skin);
        } else if let Some(&node) = self.nodes.get(&p.object).filter(|_| p.outer.is_none()) {
            let n = piece.positions.len();
            mesh.skin = Some(Skin {
                bones: vec![node],
                inverse_bind: vec![IDENTITY],
                joints: vec![[0; 4]; n],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; n],
                bind_positions: piece.positions.clone(),
                bind_normals: piece.normals.clone(),
                ..Skin::default()
            });
        }
        mesh
    }

    fn skin(&self, p: &Placed, place: &M4, source: &Source, piece: &Piece) -> Option<Skin> {
        let armature = self.deformer(p.object)?;
        let bones = &self.armatures[&armature];
        let item = self.objects[p.object];
        // Before 3.0 the object named the groups, since then the mesh.
        let of_object: Vec<String> = item.list("defbase").iter().map(|g| g.text("name")).collect();
        let groups = if source.groups.is_empty() { &of_object } else { &source.groups };
        let joint_of_group: Vec<Option<u16>> = groups
            .iter()
            .map(|g| {
                let i = bones.iter().position(|b| b.deforms && b.name == *g)?;
                // Joint 0 is the armature itself, for what no bone holds.
                u16::try_from(i + 1).ok()
            })
            .collect();
        // Copies in collections are posed, but their armature is the original.
        let armature_world = self.worlds[armature].unwrap_or(IDENTITY);
        let outer = p.outer.unwrap_or(IDENTITY);
        let here = model::mul(&inverse(&model::mul(&outer, &armature_world)), place);
        let mut skin = Skin {
            bones: vec![*self.nodes.get(&armature)?],
            inverse_bind: vec![here],
            bind_positions: piece.positions.clone(),
            bind_normals: piece.normals.clone(),
            skinned: true,
            ..Skin::default()
        };
        if p.outer.is_some() {
            return None;
        }
        for (i, b) in bones.iter().enumerate() {
            skin.bones.push(*self.bone_nodes.get(&(armature, i))?);
            skin.inverse_bind.push(model::mul(&inverse(&b.rest), &here));
        }
        let mut any = false;
        for v in &piece.source {
            let mut list: Vec<(u16, f32)> = source
                .weights
                .get(*v as usize)
                .into_iter()
                .flatten()
                .filter(|(_, w)| *w > 0.0 && w.is_finite())
                .filter_map(|(g, w)| Some(((*joint_of_group.get(*g)?)?, *w)))
                .collect();
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
            list.truncate(4);
            let sum: f32 = list.iter().map(|j| j.1).sum();
            let (mut joints, mut weights) = ([0u16; 4], [1.0, 0.0, 0.0, 0.0]);
            if sum > 1e-6 {
                any = true;
                weights[0] = 0.0;
                for (k, (joint, w)) in list.iter().enumerate() {
                    (joints[k], weights[k]) = (*joint, w / sum);
                }
            }
            skin.joints.push(joints);
            skin.weights.push(weights);
        }
        const PRESERVE_VOLUME: i64 = 1 << 2;
        let dual = item.list("modifiers").iter().any(|m| {
            m.type_name() == "ArmatureModifierData" && m.int("deformflag") & PRESERVE_VOLUME != 0
        });
        if dual {
            skin.dual_quaternion = vec![1.0; piece.positions.len()];
        }
        any.then_some(skin)
    }

    // ---- Shape keys ----

    /// The model's channels for a mesh's shape keys, in the keys' order.
    fn channels_of(&mut self, model: &mut Model, data: &Item<'a>) -> Vec<(Item<'a>, usize)> {
        let Some(key) = data.follow("key").and_then(|k| k.first()) else { return Vec::new() };
        let blocks = key.list("block");
        if key.int("type") != 1 {
            self.note("shape keys that follow time", data.id_name());
            return Vec::new();
        }
        let known = self.channels.entry(key.address()).or_insert_with(|| {
            const MUTED: i64 = 1 << 0;
            blocks
                .iter()
                .map(|b| {
                    let value = b.f32("curval").filter(|v| v.is_finite()).unwrap_or(0.0);
                    let weight = if b.int("flag") & MUTED == 0 { value } else { 0.0 };
                    let name = b.text("name");
                    model.morph_channels.push(MorphChannel { name: name.clone(), weight });
                    (name, model.morph_channels.len() - 1)
                })
                .collect()
        });
        blocks.into_iter().zip(known.iter().map(|k| k.1)).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn morphs(
        &self,
        channels: &[(Item, usize)],
        data: &Item,
        source: &Source,
        piece: &Piece,
        mesh: &Mesh,
        place: &M4,
        model: &Model,
    ) -> Vec<Morph> {
        let points = source.positions.len();
        let shapes: Vec<Vec<[f32; 3]>> = channels
            .iter()
            .map(|(block, _)| {
                let all = block.follow("data").map(|d| d.f32s()).unwrap_or_default();
                all.as_chunks::<3>().0.to_vec()
            })
            .collect();
        let basis = data.follow("key").and_then(|k| k.first()).map_or(0, |k| k.pointer("refkey"));
        let world = model::mul(&model.root, place);
        let mut out = Vec::new();
        for (i, (block, channel)) in channels.iter().enumerate() {
            let from = shapes.get(usize::try_from(block.int("relative")).unwrap_or(0));
            let (shape, Some(from)) = (&shapes[i], from) else { continue };
            if block.address() == basis || shape.len() != points || from.len() != points {
                continue;
            }
            // A vertex group may hold part of the shape back.
            let group = block.text("vgroup");
            let group = source.groups.iter().position(|g| !group.is_empty() && *g == group);
            let mut moved = MorphShape { at: 1.0, ..MorphShape::default() };
            for (k, &v) in piece.source.iter().enumerate() {
                let v = v as usize;
                let held = group.map_or(1.0, |g| {
                    let of_vertex = source.weights.get(v).into_iter().flatten();
                    of_vertex.filter(|w| w.0 == g).map(|w| w.1).sum()
                });
                let d: [f32; 3] = std::array::from_fn(|c| (shape[v][c] - from[v][c]) * held);
                if d == [0.0; 3] || !d.iter().all(|v| v.is_finite()) {
                    continue;
                }
                moved.indices.push(k as u32);
                let local = mesh.skin.is_some();
                moved.positions.push(if local { d } else { model::transform_vector(&world, d) });
            }
            if !moved.indices.is_empty() {
                out.push(Morph { channel: *channel, shapes: vec![moved] });
            }
        }
        out
    }

    // ---- Clips ----

    fn clip(&mut self, play: &Play) -> Clip {
        let all = || {
            let objects = play.objects.iter().flat_map(|o| &o.1);
            objects.chain(play.keys.iter().flat_map(|k| &k.1))
        };
        let start = all().map(|c| c.range().0).fold(f32::INFINITY, f32::min);
        let end = all().map(|c| c.range().1).fold(f32::NEG_INFINITY, f32::max);
        let mut clip = Clip { name: play.name.clone(), ..Clip::default() };
        if !(start.is_finite() && end.is_finite()) {
            return clip;
        }
        let render = self.scene.and_then(|s| s.sub("r"));
        let base = render.and_then(|r| r.f32("frs_sec_base")).filter(|b| *b > 0.0).unwrap_or(1.0);
        let fps = render.map_or(24.0, |r| r.int("frs_sec") as f32 / base);
        let fps = if fps.is_finite() && fps > 0.0 { fps } else { 24.0 };
        let mut frames: Vec<f32> = Vec::new();
        let count = (end - start).ceil().max(0.0) as usize;
        for i in 0..=count.min(MAX_FRAMES) {
            frames.push((start + i as f32).min(end));
        }
        if count > MAX_FRAMES {
            self.note("long animation", format!("{} after {MAX_FRAMES} frames", play.name));
        }
        let times: Vec<f32> = frames.iter().map(|f| (f - start) / fps).collect();
        clip.duration = times.last().copied().unwrap_or(0.0);
        for (object, curves) in &play.objects {
            if let Some(&node) = self.nodes.get(object)
                && self.moved.contains(object)
            {
                let own: Vec<_> = curves.iter().map(|c| (c.path.as_str(), c)).collect();
                let above = self.node_above(*object);
                // From the node above to the space the object's values are in.
                let parent = self.pointed(&self.objects[*object], "parent");
                let mut before = self.parent_space(*object);
                if above.is_some() {
                    let mut over = parent.map_or(IDENTITY, |p| self.world(p));
                    if let (Some(p), Some((bone, _))) = (parent, self.parent_bone(*object)) {
                        over = model::mul(&over, &self.armatures[&p][bone].posed);
                    }
                    before = model::mul(&inverse(&over), &before);
                }
                let at_rest = Transform::read(&self.objects[*object], false);
                clip.tracks.extend(track(node, &before, &at_rest, &own, &frames, &times));
            }
            let Some(bones) = self.armatures.get(object) else { continue };
            let mut of_bone: BTreeMap<String, Vec<(&str, &Curve)>> = BTreeMap::new();
            for c in curves {
                if let Some((bone, property)) = action::named(&c.path, "pose.bones") {
                    of_bone.entry(bone).or_default().push((property, c));
                }
            }
            let (mut constrained, mut own_way) = (Vec::new(), Vec::new());
            for (i, bone) in bones.iter().enumerate() {
                let Some(list) = of_bone.get(&bone.name) else { continue };
                let (Some(&node), Some(channel)) =
                    (self.bone_nodes.get(&(*object, i)), &bone.channel)
                else {
                    continue;
                };
                if bone.constrained {
                    constrained.push(bone.name.clone());
                }
                if bone.own_way {
                    own_way.push(bone.name.clone());
                }
                let above = bone.parent.map_or(IDENTITY, |p| inverse(&bones[p].rest));
                let before = model::mul(&above, &bone.rest);
                clip.tracks.extend(track(node, &before, channel, list, &frames, &times));
            }
            for name in constrained {
                self.note("bone constraints in animation", name);
            }
            for name in own_way {
                self.note("bones that do not inherit rotation or scale, in animation", name);
            }
        }
        for (key, curves) in &play.keys {
            let Some(channels) = self.channels.get(key) else { continue };
            for c in curves {
                let Some((name, "value")) = action::named(&c.path, "key_blocks") else { continue };
                let Some((_, channel)) = channels.iter().find(|k| k.0 == name) else { continue };
                clip.weights.push(WeightTrack {
                    channel: *channel,
                    times: times.clone(),
                    weights: frames.iter().map(|f| c.at(*f)).collect(),
                });
            }
        }
        clip
    }
}

/// A modifier that is on in the viewport.
fn enabled(modifier: &Item) -> bool {
    modifier.sub("modifier").is_none_or(|m| m.int("mode") & 1 != 0)
}

fn bone_world(model: &Model, bone: usize) -> M4 {
    let mut world = model.bones[bone].rest;
    let mut next = model.bones[bone].parent;
    while let Some(p) = next {
        world = model::mul(&model.bones[p].rest, &world);
        next = model.bones[p].parent;
    }
    world
}

/// The keys of one bone or object: its values at each frame, in `before`.
fn track(
    bone: usize,
    before: &M4,
    at_rest: &Transform,
    curves: &[(&str, &Curve)],
    frames: &[f32],
    times: &[f32],
) -> Option<Track> {
    const PROPERTIES: [&str; 4] = ["location", "rotation_", "scale", "delta_"];
    if !curves.iter().any(|(p, _)| PROPERTIES.iter().any(|known| p.starts_with(known))) {
        return None;
    }
    let mut out = Track { bone, times: times.to_vec(), ..Track::default() };
    let mut sheared = false;
    let mut matrices = Vec::with_capacity(frames.len());
    for frame in frames {
        let mut now = at_rest.clone();
        for (property, c) in curves {
            now.set(property, c.index, c.at(*frame));
        }
        let m = model::mul(before, &now.matrix());
        let (t, r, s) = pose::decompose(&m);
        let size = m.iter().take(3).flatten().fold(0.0f32, |a, b| a.max(b.abs()));
        let back = pose::trs(t, r, s);
        let off = m.iter().flatten().zip(back.iter().flatten());
        sheared |= off.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) > 1e-3 * size.max(1e-6);
        out.translation.push(t);
        out.rotation.push(r);
        out.scale.push(s);
        matrices.push(m);
    }
    if sheared {
        out.matrices = matrices;
    }
    Some(out)
}

/// An armature's bones, parents first, posed as they were saved.
fn read_bones(object: &Item) -> Vec<PoseBone> {
    const HINGE: i64 = 1 << 9;
    const NO_DEFORM: i64 = 1 << 12;
    const NO_SCALE: i64 = 1 << 15;
    const REST_POSITION: i64 = 1 << 0;
    let Some(data) = object.follow("data").and_then(|d| d.first()) else { return Vec::new() };
    let channels: HashMap<String, Item> = object
        .follow("pose")
        .and_then(|p| p.first())
        .map(|p| p.list("chanbase").into_iter().map(|c| (c.text("name"), c)).collect())
        .unwrap_or_default();
    let at_rest = data.int("flag") & REST_POSITION != 0;
    let mut out: Vec<PoseBone> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack: Vec<(Item, Option<usize>)> =
        data.list("bonebase").into_iter().rev().map(|b| (b, None)).collect();
    while let Some((bone, parent)) = stack.pop() {
        if !seen.insert(bone.address()) {
            continue;
        }
        let name = bone.text("name");
        let rest = bone.matrix("arm_mat").unwrap_or(IDENTITY);
        let channel = channels.get(&name);
        let transform = channel.map(|c| Transform::read(c, true));
        // Where its values alone would put it.
        let values = transform.as_ref().map_or(IDENTITY, Transform::matrix);
        let above =
            parent.map_or(IDENTITY, |p: usize| model::mul(&out[p].posed, &inverse(&out[p].rest)));
        let computed = model::mul(&model::mul(&above, &rest), &values);
        // The file keeps the pose itself, constraints included.
        let stored = channel.and_then(|c| c.matrix("pose_mat"));
        let stored = stored.filter(|m| {
            m[3][3] == 1.0 && m.iter().flatten().all(|v| v.is_finite()) && m[0] != [0.0; 4]
        });
        let posed = if at_rest { rest } else { stored.unwrap_or(computed) };
        let flag = bone.int("flag");
        out.push(PoseBone {
            name,
            parent,
            rest,
            length: bone.f32("length").unwrap_or(0.0),
            posed,
            channel: transform,
            deforms: flag & NO_DEFORM == 0,
            constrained: channel.is_some_and(|c| !c.list("constraints").is_empty()),
            own_way: parent.is_some()
                && (flag & (HINGE | NO_SCALE) != 0 || bone.int("inherit_scale_mode") != 0),
        });
        let here = Some(out.len() - 1);
        stack.extend(bone.list("childbase").into_iter().rev().map(|b| (b, here)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_modes_agree_with_each_other() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let base = Transform {
            location: [1.0, 2.0, 3.0],
            euler: [0.0, 0.0, quarter],
            quaternion: [half, 0.0, 0.0, half],
            axis_angle: [quarter, 0.0, 0.0, 2.0],
            scale: [2.0, 1.0, 1.0],
            mode: 1,
            delta_location: [0.0; 3],
            delta_euler: [0.0; 3],
            delta_quaternion: [1.0, 0.0, 0.0, 0.0],
            delta_scale: [1.0; 3],
        };
        for mode in [-1, 0, 1, 2, 3, 4, 5, 6] {
            let m = Transform { mode, ..base.clone() }.matrix();
            let p = model::transform_point(&m, [1.0, 0.0, 0.0]);
            let off = [p[0] - 1.0, p[1] - 4.0, p[2] - 3.0];
            assert!(off.iter().all(|v| v.abs() < 1e-5), "mode {mode}: {p:?}");
        }
        // X first, then Y, then Z.
        let m = Transform { euler: [quarter, quarter, 0.0], ..base.clone() }.matrix();
        let p = model::transform_vector(&m, [0.0, 1.0, 0.0]);
        assert!((p[0] - 1.0).abs() < 1e-5, "{p:?}");
        // The delta turns after the object's own rotation.
        let delta = [half, half, 0.0, 0.0];
        let m = Transform { mode: 0, delta_quaternion: delta, ..base }.matrix();
        let p = model::transform_vector(&m, [1.0, 0.0, 0.0]);
        assert!((p[2] - 2.0).abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn an_inverse_undoes_its_transform() {
        let m = pose::trs([3.0, -2.0, 5.0], [0.1, 0.5, -0.3, 0.8], [2.0, -0.5, 3.0]);
        let one = model::mul(&m, &inverse(&m));
        let off = one.iter().flatten().zip(IDENTITY.iter().flatten());
        assert!(off.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) < 1e-5);
        assert!(mirrored(&m));
        assert_eq!(inverse(&[[0.0; 4]; 4]), IDENTITY);
    }

    fn corpus(dir: std::ffi::OsString) -> Vec<std::path::PathBuf> {
        let (mut stack, mut files) = (vec![std::path::PathBuf::from(dir)], Vec::new());
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                stack.extend(std::fs::read_dir(&path).unwrap().flatten().map(|e| e.path()));
            } else if path.extension().is_some_and(|e| e == "blend") {
                files.push(path);
            }
        }
        files.sort();
        files
    }

    /// How far apart two transforms are, for their size.
    fn far(a: &M4, b: &M4) -> f32 {
        let size = a.iter().flatten().fold(1.0f32, |m, v| m.max(v.abs()));
        let off = a.iter().flatten().zip(b.iter().flatten());
        off.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) / size
    }

    /// A clip at the frame the file was saved on gives the pose it was saved in.
    #[test]
    fn clips_pass_through_the_saved_pose() {
        let Some(dir) = std::env::var_os("BHIPPI_BLEND_CORPUS") else {
            eprintln!("BHIPPI_BLEND_CORPUS not set: skipped");
            return;
        };
        let (mut same, mut off, mut warned) = (0, 0, 0);
        for path in corpus(dir) {
            let Ok(file) = BlendFile::open(std::fs::read(&path).unwrap()) else { continue };
            let mut scene = Scene::new(&file);
            let Some(render) = scene.scene.and_then(|s| s.sub("r")) else { continue };
            let (now, fps) = (render.f32("cfra").unwrap_or(0.0), render.int("frs_sec") as f32);
            let placed = scene.shown();
            let plays = scene.plays(&placed);
            let mut model = Model::default();
            scene.add_nodes(&mut model, &placed);
            let Some(play) = plays.first() else { continue };
            let clip = scene.clip(play);
            let curves = || play.objects.iter().flat_map(|o| &o.1);
            let start = curves().map(|c| c.range().0).fold(f32::INFINITY, f32::min);
            let end = curves().map(|c| c.range().1).fold(f32::NEG_INFINITY, f32::max);
            if clip.tracks.is_empty() || now < start || now > end {
                continue;
            }
            let rest = pose::bone_worlds(&model, None, 0.0);
            let time = (now - start) / fps / render.f32("frs_sec_base").unwrap_or(1.0).recip();
            let played = pose::bone_worlds(&model, Some(&clip), time);
            for track in &clip.tracks {
                let (a, b) = (&rest[track.bone], &played[track.bone]);
                // What the warnings name cannot be expected to fit.
                let told = scene.notes.contains_key("curve modifiers and easing");
                if far(a, b) < 1e-2 {
                    same += 1;
                } else if told {
                    warned += 1;
                } else {
                    off += 1;
                    let name = &model.bones[track.bone].name;
                    eprintln!("{} {name}: {}", path.display(), far(a, b));
                }
            }
        }
        eprintln!("{same} moving things in their saved pose, {off} elsewhere, {warned} warned of");
        assert!(same > 0);
        assert_eq!(off, 0);
    }

    /// Files from before 4.1 hold where Blender itself had put every object
    /// and bone: ours must agree (set BHIPPI_BLEND_CORPUS).
    #[test]
    fn placement_and_poses_match_what_blender_stored() {
        let Some(dir) = std::env::var_os("BHIPPI_BLEND_CORPUS") else {
            eprintln!("BHIPPI_BLEND_CORPUS not set: skipped");
            return;
        };
        let files = corpus(dir);
        let (mut objects, mut off, mut bones, mut bones_off) = (0, 0, 0, 0);
        for path in files {
            let Ok(file) = BlendFile::open(std::fs::read(&path).unwrap()) else { continue };
            let mut scene = Scene::new(&file);
            for i in 0..scene.objects.len() {
                let item = scene.objects[i];
                let Some(stored) = item.matrix("obmat") else { continue };
                let name = format!("{} {}", path.display(), scene.names[i]);
                if !scene.placed_by_more(i) {
                    objects += 1;
                    let ours = scene.world(i);
                    if far(&stored, &ours) > 1e-3 {
                        off += 1;
                        eprintln!("object {name}: partype {}", item.int("partype"));
                    }
                }
                for bone in scene.armatures.get(&i).into_iter().flatten() {
                    let (Some(values), false) = (&bone.channel, bone.constrained) else { continue };
                    let all = scene.armatures[&i].iter();
                    let driven = item.follow("adt").and_then(|a| a.first());
                    let driven = driven.is_some_and(|a| !a.list("drivers").is_empty());
                    if bone.own_way || driven || all.clone().any(|b| b.constrained) {
                        continue;
                    }
                    let above = bone.parent.map_or(IDENTITY, |p| {
                        let p = &scene.armatures[&i][p];
                        model::mul(&p.posed, &inverse(&p.rest))
                    });
                    let ours = model::mul(&model::mul(&above, &bone.rest), &values.matrix());
                    bones += 1;
                    if far(&bone.posed, &ours) > 1e-3 {
                        bones_off += 1;
                        eprintln!("bone {name} {}", bone.name);
                    }
                }
            }
        }
        eprintln!("{objects} objects, {off} elsewhere; {bones} bones, {bones_off} elsewhere");
        assert!(objects > 0 && bones > 0);
        assert_eq!((off, bones_off), (0, 0));
    }
}
