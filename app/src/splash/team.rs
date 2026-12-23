//! A few threads that share the splash's drawing: at most four, and never
//! more than a quarter of the computer's, so the start-up keeps the rest.

use std::sync::OnceLock;

use rayon::prelude::*;

static TEAM: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();

/// How many threads draw.
pub fn size() -> usize {
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    (cores / 4).clamp(1, 4)
}

fn run<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    let team = TEAM.get_or_init(|| {
        let named = |i| format!("splash-draw-{i}");
        let team = rayon::ThreadPoolBuilder::new().num_threads(size()).thread_name(named);
        team.start_handler(|_| super::win::hurry()).build().ok()
    });
    match team {
        Some(team) => team.install(work),
        None => work(),
    }
}

/// Does `work` for each of `items`, side by side.
pub fn each<T: Send, R: Send>(items: &mut [T], work: impl Fn(&mut T) -> R + Sync) -> Vec<R> {
    run(|| items.par_iter_mut().map(&work).collect())
}

/// Does `work` for each line (`wide` items) of `buf`, side by side.
pub fn lines<T: Send>(buf: &mut [T], wide: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    run(|| {
        buf.par_chunks_exact_mut(wide)
            .with_min_len(8)
            .enumerate()
            .for_each(|(y, line)| work(y, line));
    });
}
