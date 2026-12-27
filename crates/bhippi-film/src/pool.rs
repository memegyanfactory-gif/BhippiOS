//! Memory for pictures that is used again and again.
//!
//! Windows empties every page before a program gets it. For one picture that
//! takes longer than painting it, so what is done with goes to the next one.

use std::sync::{Mutex, PoisonError};

/// Kept at most: so many pieces, together so many bytes.
const MOST: (usize, usize) = (24, 96 << 20);
/// Less than this is quick to get anyway.
const LITTLE: usize = 32 << 10;

static FREE: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

/// So many bytes, with anything in them.
pub fn take(n: usize) -> Vec<u8> {
    let mut all = Vec::new();
    if n >= LITTLE {
        let mut free = FREE.lock().unwrap_or_else(PoisonError::into_inner);
        // The closest one; a much larger one is better kept.
        let fits = |v: &Vec<u8>| v.capacity() >= n && v.capacity() <= n * 2;
        let best = (0..free.len()).filter(|i| fits(&free[*i])).min_by_key(|i| free[*i].capacity());
        if let Some(i) = best {
            all = free.remove(i);
        }
    }
    all.truncate(n);
    all.resize(n, 0);
    all
}

/// Done with it.
pub fn give(all: Vec<u8>) {
    if all.capacity() < LITTLE {
        return;
    }
    let mut free = FREE.lock().unwrap_or_else(PoisonError::into_inner);
    free.push(all);
    // The oldest go first.
    while free.len() > MOST.0 || free.iter().map(Vec::capacity).sum::<usize>() > MOST.1 {
        free.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_given_comes_again() {
        // A size no other test uses.
        const N: usize = 7_654_321;
        let mut a = take(N);
        assert!(a.iter().all(|b| *b == 0));
        a.fill(7);
        let at = a.as_ptr();
        give(a);
        // A little less fits into it, much less does not take it away.
        let little = take(N / 3);
        assert_ne!(little.as_ptr(), at);
        let b = take(N - 1_000);
        assert_eq!((b.as_ptr(), b.len()), (at, N - 1_000));
        give(b);
        let c = take(N);
        assert_eq!((c.as_ptr(), c.len()), (at, N));
        assert!(take(0).is_empty());
        for _ in 0..40 {
            give(vec![0; 40_000]);
        }
        assert!(FREE.lock().unwrap().len() <= MOST.0);
    }
}
