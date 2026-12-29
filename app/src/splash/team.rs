//! A few threads that share the splash's drawing: at most four, and never
//! more than a quarter of the computer's, so the start-up keeps the rest.

use std::sync::OnceLock;

use rayon::prelude::*;

static TEAM: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();

/// How many threads draw.
fn size() -> usize {
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    (cores / 4).clamp(1, 4)
}

fn run(work: impl FnOnce() + Send) {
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

/// Does `work` for each line (`wide` items) of `buf`, side by side.
pub fn lines<T: Send>(buf: &mut [T], wide: usize, work: impl Fn(usize, &mut [T]) + Sync) {
    run(|| {
        buf.par_chunks_exact_mut(wide)
            .with_min_len(8)
            .enumerate()
            .for_each(|(y, line)| work(y, line));
    });
}

/// Does `work` for every `rows` lines (`wide` items each) of `buf`, the last
/// ones fewer, with the number of the first line, side by side.
pub fn bands<T: Send>(
    buf: &mut [T],
    wide: usize,
    rows: usize,
    work: impl Fn(usize, &mut [T]) + Sync,
) {
    run(|| {
        buf.par_chunks_mut(wide * rows).enumerate().for_each(|(i, band)| work(i * rows, band));
    });
}
