//! The engine's world (engine plan G2.1, §5.1, §15 "WRITE"): our own entity
//! and component store and scene tree.
//!
//! - **Entities** are handles (index + generation), so a handle to a
//!   despawned entity never reaches the entity that reuses its slot.
//! - **Stable IDs** name entities in scene files and agent tools; they
//!   survive save, load and hot reload, while handles are per run.
//! - **Components** are any `Send + Sync + 'static` type, kept in one sparse
//!   set per type ([`storage`]).
//! - **Change ticks**: writes are stamped with the world's tick; a reader
//!   with a [`ChangeCursor`] gets exactly what was added, changed and
//!   removed since its last read ([`World::read_changes`]).
//! - **Scene tree**: every entity is a root or has one parent; children keep
//!   their order; cycles are refused; despawning removes the subtree.

mod error;
pub mod scene;
mod storage;

use std::any::TypeId;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub use error::{EngineError, did_you_mean, distance};
pub use scene::{Registry, SceneComponent, load_scene, save_scene};
use storage::{AnyStorage, SparseSet};

/// A live entity in one world (index + generation).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Entity {
    index: u32,
    generation: u32,
}

/// An entity's lasting name in files and tools.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StableId(pub u64);

impl StableId {
    /// The largest id: every id is exact in JSON readers that use doubles.
    pub const MAX: u64 = (1 << 53) - 1;
}

impl std::fmt::Display for StableId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// An entity's display name.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Name(pub String);

/// Position, rotation (quaternion x, y, z, w) and scale relative to the parent.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Transform {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self { translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3] }
    }
}

impl scene::SceneComponent for Transform {
    fn check(&self) -> Result<(), String> {
        let all = self.translation.iter().chain(&self.rotation).chain(&self.scale);
        if all.clone().any(|v| !v.is_finite()) {
            return Err("every number must be finite (no NaN or infinity)".into());
        }
        if self.rotation.iter().map(|v| v * v).sum::<f32>() < 1e-12 {
            return Err("the rotation quaternion must not be all zeros".into());
        }
        Ok(())
    }
}

impl Transform {
    /// The column-major matrix of this transform.
    pub fn matrix(&self) -> [[f32; 4]; 4] {
        bhippi_formats::pose::trs(self.translation, self.rotation, self.scale)
    }
}

/// Where a reader of changes left off (see [`World::read_changes`]).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct ChangeCursor(u64);

/// What happened to one component type since a reader's last read.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Changes {
    /// Entities that gained the component (and still have it).
    pub added: Vec<Entity>,
    /// Entities whose existing component changed.
    pub changed: Vec<Entity>,
    /// Entities that lost it (removed, or despawned).
    pub removed: Vec<Entity>,
}

pub struct World {
    generations: Vec<u32>,
    alive: Vec<bool>,
    free: Vec<u32>,
    stable: Vec<StableId>,
    by_stable: HashMap<StableId, Entity>,
    next_stable: u64,
    storages: HashMap<TypeId, Box<dyn AnyStorage>>,
    parent: Vec<Option<Entity>>,
    children: Vec<Vec<Entity>>,
    roots: Vec<Entity>,
    tick: u64,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        Self {
            generations: Vec::new(),
            alive: Vec::new(),
            free: Vec::new(),
            stable: Vec::new(),
            by_stable: HashMap::new(),
            next_stable: 1,
            storages: HashMap::new(),
            parent: Vec::new(),
            children: Vec::new(),
            roots: Vec::new(),
            tick: 1,
        }
    }

    /// A new root entity with a fresh stable ID.
    pub fn spawn(&mut self) -> Entity {
        let id = StableId(self.next_stable);
        self.spawn_with_id(id).expect("fresh stable IDs are unused")
    }

    /// A new root entity with a given stable ID (when loading a file). IDs
    /// run from 1 to [`StableId::MAX`].
    pub fn spawn_with_id(&mut self, id: StableId) -> Result<Entity, EngineError> {
        if id.0 == 0 || id.0 > StableId::MAX {
            return Err(EngineError::new(
                "bad_id",
                format!("entity {id}"),
                format!("Entity ids run from 1 to {}; {} is outside that.", StableId::MAX, id.0),
            )
            .fix(format!("Use the next free id, {}.", self.next_stable)));
        }
        if let Some(&e) = self.by_stable.get(&id) {
            return Err(EngineError::new(
                "duplicate_id",
                format!("entity {id}"),
                format!("Two entities use the id {}; '{}' already has it.", id.0, self.name_of(e)),
            )
            .fix(format!(
                "Give one of them a new id (the next free one is {}).",
                self.next_stable.max(id.0.saturating_add(1))
            )));
        }
        let e = match self.free.pop() {
            Some(index) => {
                let i = index as usize;
                self.alive[i] = true;
                self.stable[i] = id;
                Entity { index, generation: self.generations[i] }
            }
            None => {
                let index = self.generations.len() as u32;
                self.generations.push(0);
                self.alive.push(true);
                self.stable.push(id);
                self.parent.push(None);
                self.children.push(Vec::new());
                Entity { index, generation: 0 }
            }
        };
        self.by_stable.insert(id, e);
        self.next_stable = self.next_stable.max(id.0.saturating_add(1));
        self.roots.push(e);
        Ok(e)
    }

    pub fn is_alive(&self, e: Entity) -> bool {
        let i = e.index as usize;
        self.alive.get(i).copied().unwrap_or(false) && self.generations[i] == e.generation
    }

    pub fn stable_id(&self, e: Entity) -> Option<StableId> {
        self.is_alive(e).then(|| self.stable[e.index as usize])
    }

    pub fn entity(&self, id: StableId) -> Option<Entity> {
        self.by_stable.get(&id).copied()
    }

    /// Live entities, in no particular order.
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.alive
            .iter()
            .enumerate()
            .filter(|(_, a)| **a)
            .map(|(i, _)| Entity { index: i as u32, generation: self.generations[i] })
    }

    pub fn len(&self) -> usize {
        self.by_stable.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_stable.is_empty()
    }

    /// Removes an entity, its components and all its descendants.
    pub fn despawn(&mut self, e: Entity) -> bool {
        if !self.is_alive(e) {
            return false;
        }
        self.detach(e);
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            let i = x.index as usize;
            stack.extend(std::mem::take(&mut self.children[i]));
            for s in self.storages.values_mut() {
                s.remove_entity(x, self.tick);
            }
            self.parent[i] = None;
            self.alive[i] = false;
            self.generations[i] = self.generations[i].wrapping_add(1);
            self.by_stable.remove(&self.stable[i]);
            self.free.push(x.index);
        }
        true
    }

    fn set<T: Send + Sync + 'static>(&self) -> Option<&SparseSet<T>> {
        self.storages.get(&TypeId::of::<T>()).and_then(|s| s.as_any().downcast_ref())
    }

    fn set_mut<T: Send + Sync + 'static>(&mut self) -> &mut SparseSet<T> {
        self.storages
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(SparseSet::<T>::default()))
            .as_any_mut()
            .downcast_mut()
            .expect("storage of its own type")
    }

    /// Adds or replaces a component; `None` when the entity is gone.
    pub fn insert<T: Send + Sync + 'static>(&mut self, e: Entity, value: T) -> Option<Option<T>> {
        if !self.is_alive(e) {
            return None;
        }
        let tick = self.tick;
        Some(self.set_mut::<T>().insert(e, value, tick))
    }

    pub fn remove<T: Send + Sync + 'static>(&mut self, e: Entity) -> Option<T> {
        if !self.is_alive(e) {
            return None;
        }
        let tick = self.tick;
        self.set_mut::<T>().remove(e, tick)
    }

    pub fn get<T: Send + Sync + 'static>(&self, e: Entity) -> Option<&T> {
        if !self.is_alive(e) {
            return None;
        }
        self.set::<T>()?.get(e)
    }

    /// A component to change; it counts as changed from now on.
    pub fn get_mut<T: Send + Sync + 'static>(&mut self, e: Entity) -> Option<&mut T> {
        if !self.is_alive(e) {
            return None;
        }
        let tick = self.tick;
        self.storages
            .get_mut(&TypeId::of::<T>())?
            .as_any_mut()
            .downcast_mut::<SparseSet<T>>()?
            .get_mut(e, tick)
    }

    pub fn has<T: Send + Sync + 'static>(&self, e: Entity) -> bool {
        self.is_alive(e) && self.set::<T>().is_some_and(|s| s.contains(e))
    }

    /// Every entity with a `T`, with its value.
    pub fn query<T: Send + Sync + 'static>(&self) -> impl Iterator<Item = (Entity, &T)> + '_ {
        self.set::<T>()
            .into_iter()
            .flat_map(|s| s.dense.iter().map(|slot| (slot.entity, &slot.value)))
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The net change to `T` since `cursor` last read, per entity, then
    /// moves the cursor on. Each entity is compared between the reader's
    /// last read and now: it is `added` if it gained the component, `removed`
    /// if it lost it, `changed` if it had it both times and it was written
    /// (or removed and added again) in between; an entity that gained and
    /// lost it in between is not reported. Each write is seen by each reader
    /// exactly once, whenever it happened in the frame.
    pub fn read_changes<T: Send + Sync + 'static>(&mut self, cursor: &mut ChangeCursor) -> Changes {
        let since = cursor.0;
        let mut out = Changes::default();
        if let Some(s) = self.set::<T>() {
            // Per entity: whether it held the component at the last read,
            // from its first removal since then (records are oldest first).
            let mut held_before: HashMap<Entity, bool> = HashMap::new();
            for r in s.removed.iter().filter(|r| r.removed > since) {
                held_before.entry(r.entity).or_insert(r.added <= since);
            }
            for slot in &s.dense {
                let before = held_before.remove(&slot.entity).unwrap_or(slot.added <= since);
                let touched = slot.added > since || slot.changed > since;
                match (before, touched) {
                    (false, _) => out.added.push(slot.entity),
                    (true, true) => out.changed.push(slot.entity),
                    (true, false) => {}
                }
            }
            // What is left lost the component; report it if it had it before.
            let mut removed: Vec<Entity> =
                held_before.into_iter().filter(|(_, before)| *before).map(|(e, _)| e).collect();
            removed.sort();
            out.removed = removed;
        }
        cursor.0 = self.tick;
        // Writes from now on carry a later tick than this read.
        self.tick += 1;
        out
    }

    /// Forgets removal records older than `cursor` (every reader that still
    /// needs them must be at or past it).
    pub fn trim_removed(&mut self, cursor: ChangeCursor) {
        for s in self.storages.values_mut() {
            s.trim_removed(cursor.0 + 1);
        }
    }

    // --- Scene tree ---

    pub fn parent(&self, e: Entity) -> Option<Entity> {
        if !self.is_alive(e) {
            return None;
        }
        self.parent[e.index as usize]
    }

    pub fn children(&self, e: Entity) -> &[Entity] {
        if !self.is_alive(e) {
            return &[];
        }
        &self.children[e.index as usize]
    }

    pub fn roots(&self) -> &[Entity] {
        &self.roots
    }

    fn detach(&mut self, e: Entity) {
        let i = e.index as usize;
        match self.parent[i].take() {
            Some(p) => self.children[p.index as usize].retain(|c| *c != e),
            None => self.roots.retain(|r| *r != e),
        }
    }

    /// Moves `child` under `parent` (or to the roots) at position `at`
    /// (the end when `None` or past the end). Refuses cycles.
    pub fn set_parent(
        &mut self,
        child: Entity,
        parent: Option<Entity>,
        at: Option<usize>,
    ) -> Result<(), EngineError> {
        let gone = |e: Entity| {
            EngineError::new("no_entity", format!("{e:?}"), "That entity does not exist.")
        };
        if !self.is_alive(child) {
            return Err(gone(child));
        }
        if let Some(p) = parent {
            if !self.is_alive(p) {
                return Err(gone(p));
            }
            let mut up = Some(p);
            while let Some(x) = up {
                if x == child {
                    return Err(EngineError::new(
                        "cycle",
                        format!("entity {}", self.stable[child.index as usize]),
                        format!(
                            "'{}' cannot go under its own descendant '{}'.",
                            self.name_of(child),
                            self.name_of(p)
                        ),
                    )
                    .fix("Choose a parent outside this entity's subtree."));
                }
                up = self.parent[x.index as usize];
            }
        }
        self.detach(child);
        self.parent[child.index as usize] = parent;
        let list = match parent {
            Some(p) => &mut self.children[p.index as usize],
            None => &mut self.roots,
        };
        let at = at.unwrap_or(list.len()).min(list.len());
        list.insert(at, child);
        Ok(())
    }

    /// Every entity in tree order: each root, then its subtree, depth first.
    pub fn walk(&self) -> Vec<Entity> {
        let mut out = Vec::with_capacity(self.len());
        let mut stack: Vec<Entity> = self.roots.iter().rev().copied().collect();
        while let Some(e) = stack.pop() {
            out.push(e);
            stack.extend(self.children[e.index as usize].iter().rev());
        }
        out
    }

    /// The entity's transform composed with its ancestors' (identity where
    /// one has none).
    pub fn world_matrix(&self, e: Entity) -> [[f32; 4]; 4] {
        let mut chain = Vec::new();
        let mut up = Some(e).filter(|e| self.is_alive(*e));
        while let Some(x) = up {
            chain.push(x);
            up = self.parent[x.index as usize];
        }
        let mut m = IDENTITY;
        for x in chain.iter().rev() {
            if let Some(t) = self.get::<Transform>(*x) {
                m = mul(&m, &t.matrix());
            }
        }
        m
    }

    /// A readable name for messages: the `Name`, else the stable ID.
    pub fn name_of(&self, e: Entity) -> String {
        match (self.get::<Name>(e), self.stable_id(e)) {
            (Some(n), _) if !n.0.is_empty() => n.0.clone(),
            (_, Some(id)) => id.to_string(),
            _ => "(gone)".into(),
        }
    }
}

const IDENTITY: [[f32; 4]; 4] =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for (c, col) in out.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    out
}

#[cfg(test)]
mod tests;
