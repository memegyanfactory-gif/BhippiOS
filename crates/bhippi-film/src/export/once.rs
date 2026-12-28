//! What many need and one makes.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

/// Everything is made once, by whoever needs it first; others wait for it.
pub struct Once<K, T>(Mutex<HashMap<K, Arc<OnceLock<T>>>>);

impl<K: Hash + Eq, T: Clone> Once<K, T> {
    pub fn new() -> Self {
        Self(Mutex::new(HashMap::new()))
    }

    pub fn all(&self) -> MutexGuard<'_, HashMap<K, Arc<OnceLock<T>>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, key: K, make: impl FnOnce() -> T) -> T {
        let one = self.all().entry(key).or_default().clone();
        one.get_or_init(make).clone()
    }
}
