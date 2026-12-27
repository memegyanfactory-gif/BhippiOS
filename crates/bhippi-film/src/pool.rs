//! Memory for pictures that is used again and again.
//!
//! Windows empties every page before a program gets it. For one picture that
//! takes longer than painting it, so what is done with goes to the next one.

use std::sync::{Mutex, PoisonError};

/// Kept at most: so many pieces, together so many bytes.
const MOST: (usize, usize) = (24, 96 << 20);
/// Less than this is quick to get anyway.
const LITTLE: usize = 32 << 10;

static POOL: Pool = Pool(Mutex::new(Vec::new()));

/// So many bytes, with anything in them.
pub fn take(n: usize) -> Vec<u8> {
    POOL.take(n)
}

/// Done with it.
pub fn give(all: Vec<u8>) {
    POOL.give(all);
}

/// The pieces nobody needs right now, the oldest first.
struct Pool(Mutex<Vec<Vec<u8>>>);

impl Pool {
    fn take(&self, n: usize) -> Vec<u8> {
        let mut all = Vec::new();
        if n >= LITTLE {
            let mut free = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            // The closest one; a much larger one is better kept.
            let fits = |v: &Vec<u8>| v.capacity() >= n && v.capacity() <= n * 2;
            let some = (0..free.len()).filter(|i| fits(&free[*i]));
            if let Some(i) = some.min_by_key(|i| free[*i].capacity()) {
                all = free.remove(i);
            }
        }
        all.truncate(n);
        all.resize(n, 0);
        all
    }

    fn give(&self, all: Vec<u8>) {
        if all.capacity() < LITTLE {
            return;
        }
        let mut free = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        free.push(all);
        while free.len() > MOST.0 || free.iter().map(Vec::capacity).sum::<usize>() > MOST.1 {
            free.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_given_comes_again() {
        const N: usize = 7_654_321;
        // One of its own: other tests draw pictures at the same time.
        let pool = Pool(Mutex::new(Vec::new()));
        let mut a = pool.take(N);
        assert!(a.iter().all(|b| *b == 0));
        a.fill(7);
        let at = a.as_ptr();
        pool.give(a);
        // A little less fits into it, much less does not take it away.
        let little = pool.take(N / 3);
        assert_ne!(little.as_ptr(), at);
        let b = pool.take(N - 1_000);
        assert_eq!((b.as_ptr(), b.len()), (at, N - 1_000));
        pool.give(b);
        let c = pool.take(N);
        assert_eq!((c.as_ptr(), c.len()), (at, N));
        assert!(pool.take(0).is_empty());
        for _ in 0..40 {
            pool.give(vec![0; 40_000]);
        }
        assert_eq!(pool.0.lock().unwrap().len(), MOST.0);
        pool.give(vec![0; MOST.1 + 1]);
        assert!(pool.0.lock().unwrap().is_empty(), "more than all of it is not kept");
    }
}
