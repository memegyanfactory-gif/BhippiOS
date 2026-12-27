//! Things that are kept as long as there is room for them. What nobody asked
//! for the longest goes first.

use std::collections::HashMap;
use std::hash::Hash;

pub struct Kept<K, V> {
    all: HashMap<K, One<V>>,
    bytes: usize,
    limit: usize,
    /// Counts every question.
    now: u64,
}

struct One<V> {
    what: V,
    bytes: usize,
    used: u64,
}

impl<K: Hash + Eq + Clone, V: Clone> Kept<K, V> {
    pub fn new(limit: usize) -> Self {
        Self { all: HashMap::new(), bytes: 0, limit, now: 0 }
    }

    pub fn get(&mut self, key: &K) -> Option<V> {
        self.now += 1;
        let one = self.all.get_mut(key)?;
        one.used = self.now;
        Some(one.what.clone())
    }

    /// Whether it is there, without counting as a question.
    pub fn has(&self, key: &K) -> bool {
        self.all.contains_key(key)
    }

    pub fn put(&mut self, key: K, what: V, bytes: usize) {
        self.now += 1;
        let one = One { what, bytes, used: self.now };
        self.bytes += bytes;
        if let Some(old) = self.all.insert(key, one) {
            self.bytes -= old.bytes;
        }
        // The newest one stays, however large it is.
        while self.bytes > self.limit && self.all.len() > 1 {
            let Some(oldest) = self.all.iter().min_by_key(|o| o.1.used) else { return };
            let key = oldest.0.clone();
            if let Some(old) = self.all.remove(&key) {
                self.bytes -= old.bytes;
            }
        }
    }

    pub fn keep(&mut self, which: impl Fn(&K) -> bool) {
        let bytes = &mut self.bytes;
        self.all.retain(|k, one| {
            let stays = which(k);
            *bytes -= if stays { 0 } else { one.bytes };
            stays
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_goes_first() {
        let mut k = Kept::new(100);
        (0..10).for_each(|i| k.put(i, i * 2, 10));
        assert_eq!((k.bytes, k.get(&0), k.get(&9)), (100, Some(0), Some(18)));
        // 0 was asked for, so 1 and 2 go.
        k.put(10, 20, 20);
        assert_eq!((k.has(&0), k.has(&1), k.has(&2), k.has(&3)), (true, false, false, true));
        assert_eq!(k.bytes, 100);
        // Another one in its place; one too large for all of it.
        k.put(10, 21, 5);
        assert_eq!((k.bytes, k.get(&10)), (85, Some(21)));
        k.keep(|i| i % 2 == 0);
        assert_eq!((k.bytes, k.all.len()), (45, 5));
        k.put(11, 0, 1_000);
        assert_eq!((k.all.len(), k.bytes, k.get(&11)), (1, 1_000, Some(0)));
    }
}
