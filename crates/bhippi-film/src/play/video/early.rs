//! While it plays, the files themselves are opened where they will be seen
//! soon. That takes far longer than one picture has, and nobody waits for it:
//! who draws takes the copy until the file is there.
//!
//! The graphics card does little else while it opens a film. So this is done
//! one by one, only while enough pictures are ready for that long, and only
//! for what is seen long enough that somebody can tell the difference.

use std::cell::OnceCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use bhippi_video::doc::Source;

use super::{AHEAD, Cut};
use crate::play::All;
use crate::stock::{Want, goes_on};
use crate::ticks::SECOND;

/// So many seconds before.
const BEFORE: f64 = 2.5;
/// What is seen before that when it begins to play comes from the copies: the
/// files would not be open in time.
const FIRST: f64 = 1.0;
/// Looked for this often.
const OFTEN: i64 = SECOND / 12;
/// What is seen for less than so many seconds is not worth it.
const LONG: f64 = 1.5;
/// So many pictures are enough.
const ENOUGH: usize = AHEAD * 2 / 3;

/// What was looked at so far.
#[derive(Default)]
struct Far {
    turn: u64,
    cut: Option<Arc<Cut>>,
    /// The next picture to look at.
    next: i64,
    /// What the one before it needs.
    last: Vec<(Arc<Source>, f64)>,
}

/// Does nothing else, for as long as the player is there.
pub fn open(all: &All) {
    let mut far = Far::default();
    let mut s = all.lock();
    while !s.quit {
        let run = s.run.filter(|r| s.fine(r.speed) && all.cards.get().is_some());
        let (Some(run), Some(cut)) = (run, s.draw.cut.clone()) else {
            far = Far::default();
            s = all.wait(s, None);
            continue;
        };
        let (turn, size) = (s.turn, s.draw.known.0);
        let now = cut.place(run.film(s.now(all))).0 as i64;
        if far.turn != turn || !far.cut.as_ref().is_some_and(|c| Arc::ptr_eq(c, &cut)) {
            let next = now + (FIRST * cut.rate.per_second() * run.speed) as i64;
            far = Far { turn, cut: Some(cut.clone()), next, last: Vec::new() };
        }
        let ahead = (BEFORE * cut.rate.per_second() * run.speed) as i64;
        far.next = far.next.max(now);
        if far.next > (now + ahead).min(cut.last()) {
            s = all.wait(s, Some(OFTEN));
            continue;
        }
        drop(s);
        let stop = || all.sound.turn.load(Ordering::Acquire) != turn;
        let seen = cut.eye.seen(cut.comp.as_deref(), far.next as f64, &*cut.stock);
        let mut view = cut.stock.view(cut.rate, Want::Fine, true, &stop);
        let needs = cut.fine(&cut.needs(&seen, size));
        let on = |source: &Source, at| {
            let is = |(s, from): &(Arc<Source>, f64)| {
                s.origin == source.origin && goes_on(*from, at, cut.rate)
            };
            far.last.iter().any(is)
        };
        // What is still seen after a while. Asked for only when it is needed.
        let later = OnceCell::new();
        let stays = |source: &Source, at: f64| {
            let long = (LONG * cut.rate.per_second() * run.speed).round();
            let f = far.next as f64 + long;
            let all = later.get_or_init(|| {
                let seen = cut.eye.seen(cut.comp.as_deref(), f, &*cut.stock);
                cut.needs(&seen, size)
            });
            all.iter().any(|(s, to, _)| s.origin == source.origin && goes_on(at, *to, cut.rate))
        };
        for (source, at, need) in &needs {
            if !on(source, *at) && stays(source, *at) && calm(all, turn) {
                view.waiting(source, *at, *need, far.next == now);
            }
        }
        far.last = needs.into_iter().map(|(s, at, _)| (s, at)).collect();
        far.next += 1;
        s = all.lock();
    }
}

/// Waits until enough pictures are ready. No: it stopped, or is elsewhere.
fn calm(all: &All, turn: u64) -> bool {
    let mut s = all.lock();
    while !s.quit && s.turn == turn {
        if s.ready.iter().filter(|m| m.order == s.order).count() >= ENOUGH {
            return true;
        }
        s = all.wait(s, Some(OFTEN));
    }
    false
}
