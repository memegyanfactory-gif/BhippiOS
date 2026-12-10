//! Component storage: one sparse set per component type. The sparse array
//! maps an entity's index to its slot in a packed array, so lookups are one
//! step and iteration walks packed memory. Each slot remembers the tick it
//! was added at and the tick it last changed at; removals are logged with
//! their tick (and the removed slot's added tick), so readers can work out
//! exactly what changed since they last ran.

use std::any::Any;

use super::Entity;

const EMPTY: u32 = u32::MAX;

pub(crate) struct Slot<T> {
    pub value: T,
    pub entity: Entity,
    pub added: u64,
    pub changed: u64,
}

/// One removal: the entity, when it was removed, and when the removed
/// value had been added.
#[derive(Clone, Copy)]
pub(crate) struct Removal {
    pub entity: Entity,
    pub removed: u64,
    pub added: u64,
}

pub(crate) struct SparseSet<T> {
    sparse: Vec<u32>,
    pub dense: Vec<Slot<T>>,
    /// Removals not yet trimmed, oldest first.
    pub removed: Vec<Removal>,
}

impl<T> Default for SparseSet<T> {
    fn default() -> Self {
        Self { sparse: Vec::new(), dense: Vec::new(), removed: Vec::new() }
    }
}

impl<T> SparseSet<T> {
    pub fn slot_of(&self, e: Entity) -> Option<usize> {
        let at = *self.sparse.get(e.index as usize)?;
        (at != EMPTY && self.dense[at as usize].entity == e).then_some(at as usize)
    }

    /// Adds or replaces `e`'s value; a replacement counts as a change.
    pub fn insert(&mut self, e: Entity, value: T, tick: u64) -> Option<T> {
        if let Some(at) = self.slot_of(e) {
            let slot = &mut self.dense[at];
            slot.changed = tick;
            return Some(std::mem::replace(&mut slot.value, value));
        }
        let i = e.index as usize;
        if self.sparse.len() <= i {
            self.sparse.resize(i + 1, EMPTY);
        }
        self.sparse[i] = self.dense.len() as u32;
        self.dense.push(Slot { value, entity: e, added: tick, changed: tick });
        None
    }

    pub fn remove(&mut self, e: Entity, tick: u64) -> Option<T> {
        let at = self.slot_of(e)?;
        let last = self.dense.len() - 1;
        if at != last {
            let moved = self.dense[last].entity;
            self.sparse[moved.index as usize] = at as u32;
        }
        self.sparse[e.index as usize] = EMPTY;
        let slot = self.dense.swap_remove(at);
        self.removed.push(Removal { entity: e, removed: tick, added: slot.added });
        Some(slot.value)
    }

    pub fn get(&self, e: Entity) -> Option<&T> {
        self.slot_of(e).map(|at| &self.dense[at].value)
    }

    /// `e`'s value to change; marks it changed at `tick`.
    pub fn get_mut(&mut self, e: Entity, tick: u64) -> Option<&mut T> {
        let at = self.slot_of(e)?;
        let slot = &mut self.dense[at];
        slot.changed = tick;
        Some(&mut slot.value)
    }

    pub fn contains(&self, e: Entity) -> bool {
        self.slot_of(e).is_some()
    }
}

/// What the world needs from a storage without knowing its type.
pub(crate) trait AnyStorage: Any + Send + Sync {
    fn remove_entity(&mut self, e: Entity, tick: u64);
    fn trim_removed(&mut self, before: u64);
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Send + Sync + 'static> AnyStorage for SparseSet<T> {
    fn remove_entity(&mut self, e: Entity, tick: u64) {
        self.remove(e, tick);
    }

    fn trim_removed(&mut self, before: u64) {
        self.removed.retain(|r| r.removed >= before);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
