//! A cheap count of which views are drawn, for chasing redraws: with
//! `BHIPPI_RENDER_STATS=1`, each view's render (and each streamed delta) is
//! counted and the counts are printed once a second as
//! `RENDERS delta=30 chat_view=30 workspace=0 …`. Off, a call is one
//! cached flag check.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("BHIPPI_RENDER_STATS").is_ok_and(|v| v != "0" && !v.is_empty())
    })
}

#[derive(Default)]
struct Stats {
    since: Option<Instant>,
    counts: BTreeMap<&'static str, u32>,
}

thread_local! {
    static STATS: RefCell<Stats> = RefCell::new(Stats::default());
}

/// Counts one `name` (a view's render, or `delta`).
pub fn count(name: &'static str) {
    if !enabled() {
        return;
    }
    STATS.with_borrow_mut(|stats| {
        let now = Instant::now();
        let since = *stats.since.get_or_insert(now);
        *stats.counts.entry(name).or_default() += 1;
        if now.duration_since(since) >= Duration::from_secs(1) {
            let line: Vec<String> =
                stats.counts.iter().map(|(name, n)| format!("{name}={n}")).collect();
            println!("RENDERS {}", line.join(" "));
            stats.counts.clear();
            stats.since = Some(now);
        }
    });
}
