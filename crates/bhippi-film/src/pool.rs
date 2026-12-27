//! Memory for pictures that is used again and again.
//!
//! Windows empties every page before a program gets it. For one picture that
//! takes longer than painting it, so what is done with goes to the next one.

use std::sync::{Mutex, PoisonError};

/// Kept at most: so many pieces, together so many bytes; or four of the
/// largest, where a single one is a good part of that.
const MOST: (usize, usize) = (24, 96 << 20);
/// Never more than this.
const LARGE: usize = 256 << 20;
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
            // Of two alike the last one: it is still close to the processor.
            let some = (0..free.len()).rev().filter(|i| fits(&free[*i]));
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
        let size = |v: &Vec<u8>| v.capacity();
        let most = free.iter().map(size).max().map_or(0, |n| (n * 4).min(LARGE)).max(MOST.1);
        while free.len() > MOST.0 || free.iter().map(size).sum::<usize>() > most {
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
        // The newest of two alike.
        let [a, b] = [1, 2].map(|_| vec![0; 200_000]);
        let last = b.as_ptr();
        pool.give(a);
        pool.give(b);
        let one = pool.take(200_000);
        assert_eq!(one.as_ptr(), last);
        let kept = || pool.0.lock().unwrap().iter().map(Vec::capacity).sum::<usize>();
        for _ in 0..9 {
            pool.give(vec![0; 40 << 20]);
        }
        assert_eq!(kept(), 160 << 20, "four large ones");
        pool.give(vec![0; LARGE + 1]);
        assert_eq!(kept(), 0, "more than all of it is not kept");
    }
}
