//! Animated 3D characters (engine plan G5.5a): which clip of its model an
//! entity plays, with crossfades, blend shapes and things held by a bone.
//!
//! The fixed-step simulation owns the times, so a replay shows the same
//! poses; [`pose`] turns them into bone transforms for the renderer, which
//! bends the mesh on the GPU. [`Rigs`] keeps the skeleton and clips of each
//! model file, read once.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_formats::{Aim, Belt, Bone, Clip, Model, MorphChannel, Viewpoint, pose as posing};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::inspect::{Details, FieldKind};
use crate::moves::{self, Mover, Moves};
use crate::render::{MeshRenderer, math};
use crate::world::{EngineError, Entity, Registry, SceneComponent, Transform, World, did_you_mean};

type M4 = [[f32; 4]; 4];

/// Clips fading out at once; the oldest makes room.
const MOST_LAYERS: usize = 4;

/// Plays the clips of the entity's model file (its `mesh`). Set `clip` from
/// a script to switch: the old one fades into the new one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Animation {
    /// A clip of the model by name; empty is the pose the model was made in.
    pub clip: String,
    pub playing: bool,
    /// Start again at the end, or stay on the last pose.
    pub looping: bool,
    /// 1 is as made, 2 twice as fast, below 0 backwards.
    pub speed: f32,
    /// Seconds to blend from the old clip to a new one.
    pub fade: f32,
    /// Blend shapes by name, 0 to 1 ("smile": 0.5). They win over the clip.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub shapes: BTreeMap<String, f32>,
    /// Seconds into the clip. The engine moves it; set it to 0 to start again.
    pub time: f32,
    /// A clip that does not loop has ended (kept by the engine).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub finished: bool,
    /// The crossfade going on (kept by the engine).
    #[serde(skip_serializing_if = "Fade::is_idle")]
    pub fading: Fade,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            clip: String::new(),
            playing: true,
            looping: true,
            speed: 1.0,
            fade: 0.2,
            shapes: BTreeMap::new(),
            time: 0.0,
            finished: false,
            fading: Fade::default(),
        }
    }
}

/// Where a crossfade stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Fade {
    /// The clip last played, to notice a new one.
    pub current: Option<String>,
    /// The clips fading out, the oldest first.
    pub from: Vec<Layer>,
    /// How much the current clip covers them, 0 to 1.
    pub cover: f32,
}

impl Fade {
    fn is_idle(&self) -> bool {
        *self == Self::default()
    }
}

/// A clip on its way out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub clip: String,
    pub time: f32,
    pub looping: bool,
    /// How much it covered the ones before it when it was replaced.
    pub cover: f32,
}

impl SceneComponent for Animation {
    fn check(&self) -> Result<(), String> {
        if !self.speed.is_finite() {
            return Err("speed must be a number".into());
        }
        if !(self.fade.is_finite() && self.fade >= 0.0) {
            return Err("fade is in seconds, 0 or more".into());
        }
        if !self.time.is_finite() {
            return Err("time must be a number".into());
        }
        match self.shapes.iter().find(|(_, v)| !v.is_finite()) {
            Some((name, _)) => Err(format!("shape \"{name}\" must be a number")),
            None => Ok(()),
        }
    }
}

/// Follows a bone of the model on its parent: a hand, the head, the barrel of
/// a turret. The engine sets this entity's transform; put the held thing
/// under it and move that to fit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Socket {
    /// The bone's name in the model file, or a place to look from that the
    /// file of a vehicle has ("Bridge"): a camera there looks the right way.
    pub bone: String,
}

impl SceneComponent for Socket {
    fn check(&self) -> Result<(), String> {
        if self.bone.is_empty() {
            return Err("name the bone to follow (\"bone\": \"hand_r\")".into());
        }
        Ok(())
    }
}

/// Moves named parts of the entity's model file: turns and steers the wheels
/// of a car, opens a door or a lid. Only the picture moves; colliders stay.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Parts {
    /// By the part's name in the file: how far it is from where the file has
    /// it, along and around its own axes. Parts under it come along.
    pub moved: BTreeMap<String, Transform>,
}

impl SceneComponent for Parts {
    fn check(&self) -> Result<(), String> {
        self.moved.iter().try_for_each(|(n, t)| t.check().map_err(|e| format!("part \"{n}\": {e}")))
    }
}

pub fn register(registry: &mut Registry) {
    registry.register::<Animation>("animation");
    registry.register::<Socket>("socket");
    registry.register::<Parts>("parts");
}

/// The moving side of a model file, kept without its meshes.
#[derive(Debug)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub clips: Vec<Clip>,
    pub channels: Vec<MorphChannel>,
    /// What can move by itself, and the places to look from.
    pub movers: Vec<Mover>,
    /// What keeps pointing at another part.
    pub aims: Vec<Aim>,
    pub belts: Vec<Belt>,
    pub views: Vec<Viewpoint>,
    root: M4,
}

impl Rig {
    /// The skeleton, clips and blend-shape names of `model`.
    pub fn of(model: &Model) -> Self {
        Self {
            bones: model.bones.clone(),
            clips: model.clips.clone(),
            channels: model.morph_channels.clone(),
            movers: moves::movers(model),
            aims: model.aims.clone(),
            belts: model.belts.clone(),
            views: model.views.clone(),
            root: model.root,
        }
    }

    /// A bone's parent; readers put it before its children.
    fn parent(&self, bone: usize) -> Option<usize> {
        self.bones[bone].parent.filter(|p| *p < bone)
    }

    pub fn clip(&self, name: &str) -> Option<&Clip> {
        self.clips.iter().find(|c| c.name == name)
    }

    /// Why `name` is no clip of this model, if it is not.
    fn check_clip(&self, name: &str) -> Result<(), EngineError> {
        if name.is_empty() || self.clip(name).is_some() {
            return Ok(());
        }
        Err(unknown("unknown_clip", "clip", name, self.clips.iter().map(|c| c.name.as_str())))
    }

    fn check_shape(&self, name: &str) -> Result<(), EngineError> {
        if self.channels.iter().any(|c| c.name == name) {
            return Ok(());
        }
        Err(unknown(
            "unknown_shape",
            "blend shape",
            name,
            self.channels.iter().map(|c| c.name.as_str()),
        ))
    }

    /// What a socket can follow; the links of belts are too many to name.
    fn stands(&self) -> impl Iterator<Item = &str> + Clone {
        self.bones
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.belts.iter().any(|b| b.links.contains(i)))
            .map(|(_, b)| &b.name)
            .chain(self.views.iter().map(|v| &v.name))
            .map(|n| n.as_str())
    }

    fn check_bone(&self, name: &str) -> Result<(), EngineError> {
        if self.stands().any(|n| n == name) {
            return Ok(());
        }
        Err(unknown("unknown_bone", "bone", name, self.stands()))
    }

    /// Where a bone, or a place to look from, is with the bones at `worlds`.
    fn stand(&self, name: &str, worlds: &[M4]) -> Option<M4> {
        if let Some(i) = self.bones.iter().position(|b| b.name == name) {
            return worlds.get(i).copied();
        }
        let v = self.views.iter().find(|v| v.name == name)?;
        // It is told as the file stands, and goes where its node goes.
        let rest = posing::bones_at(&self.bones, &self.root, None, 0.0);
        let by = math::mul(worlds.get(v.node)?, &math::invert(rest.get(v.node)?));
        let look = math::look_to(v.at, math::sub(v.to, v.at), [0.0, 1.0, 0.0]);
        Some(math::mul(&by, &math::invert(&look)))
    }

    /// Why `name` is no part that can move by itself, if it is not.
    pub fn check_mover(&self, name: &str) -> Result<(), EngineError> {
        if self.movers.iter().any(|m| m.answers(name)) {
            return Ok(());
        }
        let mut labels: Vec<&str> = Vec::new();
        for label in self.movers.iter().filter_map(Mover::label) {
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
        let near = did_you_mean(name, self.movers.iter().flat_map(Mover::names));
        Err(unknown("unknown_part", "moving part", name, labels.into_iter()).suggest(near))
    }

    /// Why one of the parts `moves` tells of cannot move.
    pub fn check_moves(&self, moves: &Moves) -> Result<(), EngineError> {
        moves.to.keys().try_for_each(|name| self.check_mover(name))
    }

    /// Why one of `parts` is no part of this model.
    pub fn check_parts(&self, parts: &Parts) -> Result<(), EngineError> {
        let names = || self.bones.iter().map(|b| b.name.as_str());
        match parts.moved.keys().find(|n| !names().any(|b| b == *n)) {
            Some(n) => Err(unknown("unknown_part", "part", n, names())),
            None => Ok(()),
        }
    }

    /// The bone and those it hangs on, from it upwards.
    pub fn chain(&self, bone: usize) -> impl Iterator<Item = &Bone> {
        std::iter::successors(Some(bone), |b| self.parent(*b)).map(|b| &self.bones[b])
    }
}

fn unknown<'a>(
    code: &str,
    what: &str,
    name: &str,
    all: impl Iterator<Item = &'a str> + Clone,
) -> EngineError {
    let near = did_you_mean(name, all.clone());
    let mut names: Vec<&str> = all.take(21).collect();
    if names.len() > 20 {
        names[20] = "…";
    }
    let fix = if names.is_empty() {
        format!("This model has no {what}s. Use one that has, or leave this out.")
    } else {
        format!("It has: {}.", names.join(", "))
    };
    EngineError::new(code, "", format!("The model has no {what} named \"{name}\"."))
        .suggest(near)
        .fix(fix)
}

/// The rigs of a project's model files, each read once.
pub struct Rigs {
    project: PathBuf,
    rigs: HashMap<String, Option<Arc<Rig>>>,
    /// Wrong names and unreadable files, each once.
    pub errors: Vec<String>,
    told: Vec<String>,
}

impl Rigs {
    pub fn new(project: &Path) -> Self {
        Self {
            project: project.to_path_buf(),
            rigs: HashMap::new(),
            errors: Vec::new(),
            told: Vec::new(),
        }
    }

    /// A model without a file.
    #[cfg(test)]
    pub(crate) fn keep(&mut self, file: &str, model: &Model) {
        self.rigs.insert(file.to_string(), Some(Arc::new(Rig::of(model))));
    }

    pub fn project(&self) -> &Path {
        &self.project
    }

    /// The rig of a file that somebody else has read.
    pub(crate) fn known(&mut self, file: &str, rig: Arc<Rig>) {
        self.rigs.entry(file.to_string()).or_insert(Some(rig));
    }

    pub fn get(&mut self, file: &str) -> Option<Arc<Rig>> {
        if let Some(r) = self.rigs.get(file) {
            return r.clone();
        }
        // Its pictures are not needed here.
        let rig = match bhippi_formats::read_parts(&self.project.join(file)) {
            Ok(m) => Some(Arc::new(Rig::of(&m))),
            Err(e) => {
                self.report(format!("animation of {file}: {e}"));
                None
            }
        };
        self.rigs.insert(file.to_string(), rig.clone());
        rig
    }

    fn report(&mut self, line: String) {
        if !self.told.contains(&line) {
            self.told.push(line.clone());
            self.errors.push(line);
        }
    }

    pub(crate) fn refuse(&mut self, who: String, e: &EngineError) {
        self.report(format!("{who}: {}", told(e)));
    }
}

/// What is wrong with a name, which one may be meant, and which there are.
pub(crate) fn told(e: &EngineError) -> String {
    let near = e.did_you_mean.first().map(|n| format!(" Did you mean \"{n}\"?"));
    format!("{}{} {}", e.message, near.unwrap_or_default(), e.fix)
}

/// The model file an entity draws.
fn model_of(world: &World, e: Entity) -> Option<&str> {
    world.get::<MeshRenderer>(e)?.model.as_deref()
}

/// `time` moved on by `step` in a clip of `length` seconds, and whether it
/// ran out.
fn advance(time: f32, step: f32, length: f32, looping: bool) -> (f32, bool) {
    let t = time + step;
    if length <= 0.0 {
        return (0.0, !looping);
    }
    if looping {
        // At the very end the last pose shows, not the first.
        let t = if t > length || t < 0.0 { t.rem_euclid(length) } else { t };
        return (t, false);
    }
    let ended = if step < 0.0 { t <= 0.0 } else { t >= length };
    (t.clamp(0.0, length), ended)
}

/// Moves every animation on by `dt` seconds and puts sockets on their bones.
pub fn animate(world: &mut World, rigs: &mut Rigs, dt: f32) {
    let all: Vec<Entity> = world.query::<Animation>().map(|(e, _)| e).collect();
    for e in all {
        let Some(rig) = model_of(world, e).map(str::to_string).and_then(|f| rigs.get(&f)) else {
            continue;
        };
        let Some(old) = world.get::<Animation>(e) else { continue };
        let named = rig.check_clip(&old.clip);
        let shaped = old.shapes.keys().try_for_each(|name| rig.check_shape(name));
        let mut a = old.clone();
        step(&mut a, &rig, dt);
        let changed = a != *old;
        for problem in [named, shaped].into_iter().filter_map(Result::err) {
            rigs.refuse(world.name_of(e), &problem);
        }
        if changed {
            world.insert(e, a);
        }
    }
    follow(world, rigs);
}

/// One entity's animation, `dt` seconds on. A clip the model does not have
/// leaves the one before it playing.
fn step(a: &mut Animation, rig: &Rig, dt: f32) {
    let wanted = match &a.fading.current {
        Some(now) if rig.check_clip(&a.clip).is_err() => now.clone(),
        _ => a.clip.clone(),
    };
    match &a.fading.current {
        // The first clip starts at once, at the time the scene gives it.
        None => a.fading = Fade { current: Some(wanted.clone()), from: Vec::new(), cover: 1.0 },
        Some(now) if *now != wanted => {
            let cover = if a.fading.from.is_empty() { 1.0 } else { a.fading.cover };
            let old = Layer { clip: now.clone(), time: a.time, looping: a.looping, cover };
            a.fading.from.push(old);
            if a.fading.from.len() > MOST_LAYERS {
                a.fading.from.remove(0);
            }
            a.fading.cover = 0.0;
            a.fading.current = Some(wanted.clone());
            a.time = 0.0;
        }
        Some(_) => {}
    }
    if a.playing {
        let length = |name: &str| rig.clip(name).map_or(0.0, |c| c.duration);
        let by = dt * a.speed;
        (a.time, a.finished) = advance(a.time, by, length(&wanted), a.looping);
        for l in &mut a.fading.from {
            l.time = advance(l.time, by, length(&l.clip), l.looping).0;
        }
    }
    // A fade goes on while paused, so a clip set then is seen.
    a.fading.cover = if a.fade > 0.0 { (a.fading.cover + dt / a.fade).min(1.0) } else { 1.0 };
    if a.fading.cover >= 1.0 {
        a.fading.from.clear();
    }
}

/// A model and where its bones stand.
type Standing = (Arc<Rig>, Vec<M4>);

/// Puts every socket on its bone, as its parent's model stands now.
pub fn follow(world: &mut World, rigs: &mut Rigs) {
    let all: Vec<(Entity, String)> =
        world.query::<Socket>().map(|(e, s)| (e, s.bone.clone())).collect();
    let mut poses: HashMap<Entity, Option<Standing>> = HashMap::new();
    for (e, bone) in all {
        let Some(parent) = world.parent(e) else { continue };
        let posed = poses.entry(parent).or_insert_with(|| {
            let rig = model_of(world, parent).map(str::to_string).and_then(|f| rigs.get(&f))?;
            let mut worlds = pose(&rig, world.get::<Animation>(parent)).bones;
            place(&rig, &moves::shifts(world, parent, &rig), &mut worlds);
            Some((rig, worlds))
        });
        let Some((rig, worlds)) = posed else { continue };
        let Some(at) = rig.stand(&bone, worlds) else {
            if let Err(problem) = rig.check_bone(&bone) {
                rigs.refuse(world.name_of(e), &problem);
            }
            continue;
        };
        // Only where and which way round: a held thing keeps its own size.
        let (translation, rotation, _) = posing::decompose(&at);
        let t = Transform { translation, rotation, scale: [1.0; 3] };
        if world.get::<Transform>(e) != Some(&t) {
            world.insert(e, t);
        }
    }
}

/// The names the model file has for an entity's clip and bone, as choices
/// for the inspector.
pub fn offer(world: &World, rigs: &mut Rigs, details: &mut Details) {
    let Some(e) = world.entity(details.id) else { return };
    let mut rig_of = |e: Entity| model_of(world, e).map(str::to_string).and_then(|f| rigs.get(&f));
    for part in &mut details.parts {
        let (path, options): (_, Vec<String>) = match part.component.as_str() {
            "animation" => {
                let Some(rig) = rig_of(e) else { continue };
                // Empty is the pose the model was made in.
                let names = rig.clips.iter().map(|c| c.name.clone());
                ("/clip", std::iter::once(String::new()).chain(names).collect())
            }
            "socket" => {
                let Some(rig) = world.parent(e).and_then(&mut rig_of) else { continue };
                ("/bone", rig.stands().map(str::to_string).collect())
            }
            _ => continue,
        };
        if let Some(f) = part.fields.iter_mut().find(|f| f.path == path) {
            f.kind = FieldKind::Choice { options };
        }
    }
}

/// A model as it stands: each bone's place in the model's own space, and
/// how much of each blend shape shows.
pub struct Pose {
    pub bones: Vec<M4>,
    pub shapes: Vec<f32>,
}

/// The pose an animation shows now; `None` is the model at rest.
pub fn pose(rig: &Rig, a: Option<&Animation>) -> Pose {
    let at = |name: &str, time: f32| {
        let clip = rig.clip(name);
        (
            posing::bones_at(&rig.bones, &rig.root, clip, time),
            posing::weights_at(&rig.channels, clip, time),
        )
    };
    let Some(a) = a else {
        let (bones, shapes) = at("", 0.0);
        return Pose { bones, shapes };
    };
    let now = a.fading.current.as_deref().unwrap_or(&a.clip);
    let (mut bones, mut shapes) = at(now, a.time);
    if let Some((first, rest)) = a.fading.from.split_first() {
        let (b, s) = at(&first.clip, first.time);
        let mut under = (locals(rig, &b), s);
        for l in rest {
            let (b, s) = at(&l.clip, l.time);
            blend(&mut under, (locals(rig, &b), s), l.cover);
        }
        blend(&mut under, (locals(rig, &bones), shapes), a.fading.cover);
        shapes = under.1;
        bones.clear();
        for (i, (t, r, s)) in under.0.into_iter().enumerate() {
            let m = posing::trs(t, r, s);
            let m = rig.parent(i).map_or(m, |p| math::mul(&bones[p], &m));
            bones.push(m);
        }
    }
    for (name, weight) in &a.shapes {
        if let Some(i) = rig.channels.iter().position(|c| c.name == *name) {
            shapes[i] = *weight;
        }
    }
    Pose { bones, shapes }
}

/// Moves `bones` (where each stands) by their `shifts` (`moves::shifts`).
pub fn place(rig: &Rig, shifts: &[Option<M4>], bones: &mut [M4]) {
    if shifts.is_empty() {
        return;
    }
    let before = bones.to_vec();
    for i in 0..bones.len() {
        if let Some(p) = rig.parent(i).filter(|p| bones[*p] != before[*p]) {
            let own = math::mul(&math::invert(&before[p]), &before[i]);
            bones[i] = math::mul(&bones[p], &own);
        }
        if let Some(by) = shifts.get(i).copied().flatten() {
            bones[i] = math::mul(&bones[i], &by);
        }
    }
}

/// For each bone, what takes the meshes on it from where the file has them
/// to where their `shifts` have them; `None`, or nothing at all, where
/// nothing moved.
pub fn moved(rig: &Rig, shifts: &[Option<M4>]) -> Vec<Option<M4>> {
    if shifts.is_empty() {
        return Vec::new();
    }
    let rest = posing::bones_at(&rig.bones, &rig.root, None, 0.0);
    let mut now = rest.clone();
    place(rig, shifts, &mut now);
    let by = |(now, rest): (&M4, &M4)| (now != rest).then(|| math::mul(now, &math::invert(rest)));
    now.iter().zip(&rest).map(by).collect()
}

/// Where each bone is when its parts are moved like this.
pub(crate) fn stood(rig: &Rig, shifts: &[Option<M4>]) -> Vec<M4> {
    let mut now = posing::bones_at(&rig.bones, &rig.root, None, 0.0);
    if !shifts.is_empty() {
        place(rig, shifts, &mut now);
    }
    now
}

type Trs = ([f32; 3], [f32; 4], [f32; 3]);

/// Each bone's place relative to its parent, so blending two poses turns
/// limbs instead of shortening them.
fn locals(rig: &Rig, worlds: &[M4]) -> Vec<Trs> {
    worlds
        .iter()
        .enumerate()
        .map(|(i, w)| match rig.parent(i) {
            Some(p) => posing::decompose(&math::mul(&math::invert(&worlds[p]), w)),
            None => posing::decompose(w),
        })
        .collect()
}

/// Covers `under` with `over` by `f` (0 to 1).
fn blend(under: &mut (Vec<Trs>, Vec<f32>), over: (Vec<Trs>, Vec<f32>), f: f32) {
    let mix = |a: f32, b: f32| a + (b - a) * f;
    for (a, b) in under.0.iter_mut().zip(over.0) {
        a.0 = std::array::from_fn(|i| mix(a.0[i], b.0[i]));
        a.1 = posing::slerp(a.1, b.1, f);
        a.2 = std::array::from_fn(|i| mix(a.2[i], b.2[i]));
    }
    for (a, b) in under.1.iter_mut().zip(over.1) {
        *a = mix(*a, b);
    }
}

/// Clips, blend shapes and bones a scene names that its models do not have.
pub fn check(world: &World, rigs: &mut Rigs, file: &str) -> Vec<EngineError> {
    let mut out = Vec::new();
    let mut add = |e: Entity, part: &str, found: Result<(), EngineError>| {
        if let Err(mut problem) = found {
            problem.location = format!("{file}: {}/{part}", world.name_of(e));
            out.push(problem);
        }
    };
    let model = "Give it a mesh with a model file that has clips.";
    for (e, a) in world.query::<Animation>() {
        let Some(model_file) = model_of(world, e) else {
            let none = EngineError::new("no_model", "", "This animation has no model to move.");
            add(e, "animation", Err(none.fix(model)));
            continue;
        };
        // A file that is missing or unreadable is reported as such.
        let Some(rig) = rigs.get(model_file) else { continue };
        add(e, "animation/clip", rig.check_clip(&a.clip));
        for name in a.shapes.keys() {
            add(e, "animation/shapes", rig.check_shape(name));
        }
    }
    for (e, s) in world.query::<Socket>() {
        let Some(model_file) = world.parent(e).and_then(|p| model_of(world, p)) else {
            let none = EngineError::new("no_model", "", "A socket follows a bone of its parent.");
            add(e, "socket", Err(none.fix("Put it under the entity with the model.")));
            continue;
        };
        let Some(rig) = rigs.get(model_file) else { continue };
        add(e, "socket/bone", rig.check_bone(&s.bone));
    }
    for (e, p) in world.query::<Parts>() {
        let Some(model_file) = model_of(world, e) else {
            let none =
                EngineError::new("no_model", "", "There is no model whose parts could move.");
            add(e, "parts", Err(none.fix("Give it a mesh with a model file.")));
            continue;
        };
        let Some(rig) = rigs.get(model_file) else { continue };
        add(e, "parts/moved", rig.check_parts(p));
    }
    for (e, m) in world.query::<Moves>() {
        let Some(model_file) = model_of(world, e) else {
            let none =
                EngineError::new("no_model", "", "There is no model whose parts could move.");
            add(
                e,
                "moves",
                Err(none.fix("Put it on the entity with the mesh and its model file.")),
            );
            continue;
        };
        let Some(rig) = rigs.get(model_file) else { continue };
        add(e, "moves/to", rig.check_moves(m));
    }
    out
}

#[cfg(test)]
#[path = "anim_tests.rs"]
mod tests;
