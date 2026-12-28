//! Who works on which video right now, for everything that shows it: the
//! pointers over the timeline, the marks in the header, the cards of all
//! videos. An agent is there from the first thing it does with a video until
//! its turn ends.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use bhippi_video::{Id, Kind, Video, Who};
use gpui::{App, Context, Global, Subscription};

use super::chat_of;
use crate::cut::key;

/// Somebody who did not ask for anything for so long does not work on it any
/// more, whatever became of them.
const SILENT: Duration = Duration::from_secs(12 * 60);
/// On a card nobody is nearer to its edges than this, in parts of it.
const EDGE: f32 = 0.12;

/// Where on the card of a video somebody is, in parts of it, and where they
/// were before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stands {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub since: Instant,
}

struct Here {
    who: Who,
    /// When somebody heard of them last. That it changes is nothing to see.
    last: Cell<Instant>,
    at: Stands,
}

#[derive(Default)]
struct AtWork(HashMap<String, Vec<Here>>);

impl Global for AtWork {}

impl AtWork {
    fn at(&self, which: &Path) -> impl Iterator<Item = &Here> {
        let all = self.0.get(&key(which)).map(Vec::as_slice).unwrap_or_default();
        all.iter().filter(|h| h.last.get().elapsed() < SILENT)
    }
}

/// Somebody works on this video now.
pub(crate) fn comes(who: &Who, which: &Path, cx: &mut App) {
    let known = cx.try_global::<AtWork>();
    if let Some(here) = known.and_then(|a| a.at(which).find(|h| h.who.key == who.key)) {
        return here.last.set(Instant::now());
    }
    let now = Instant::now();
    let all = cx.default_global::<AtWork>().0.entry(key(which)).or_default();
    all.retain(|h| h.who.key != who.key);
    // Not all of them on the same spot.
    let n = all.len() as f32;
    let spot = [0.5 + (n % 3.) * 0.14 - 0.1, 0.5 + (n % 4.) * 0.1 - 0.12];
    let at = Stands { from: spot, to: spot, since: now };
    // The one who leads comes first.
    let i = if who.key.contains('/') { all.len() } else { 0 };
    all.insert(i, Here { who: who.clone(), last: Cell::new(now), at });
}

/// They did something to these clips: on the card they go where that is.
pub(crate) fn works_at(who: &Who, which: &Path, video: &Video, clips: &[Id], cx: &mut App) {
    comes(who, which, cx);
    let Some(to) = clips.iter().find_map(|id| spot(video, id)) else { return };
    let all = cx.global_mut::<AtWork>().0.get_mut(&key(which));
    let Some(here) = all.and_then(|a| a.iter_mut().find(|h| h.who.key == who.key)) else { return };
    here.at = Stands { from: here.at.now(Instant::now()), to, since: Instant::now() };
}

/// A clip lies so far along the video, and its kind so far down.
fn spot(video: &Video, id: &Id) -> Option<[f32; 2]> {
    let (comp, clip) = video.clip(id)?;
    // What is in a comp is where the comp is seen.
    let shown = match comp {
        None => clip,
        Some(comp) => video.main.clips().map(|(_, c)| c).find(|c| c.comp() == Some(comp))?,
    };
    let (track, _) = video.main.clips().find(|(_, c)| c.id == shown.id)?;
    let end = video.main.end().max(1) as f32;
    let x = (shown.at + shown.length / 2) as f32 / end;
    let y = match track.kind {
        Kind::Titles => 0.42,
        Kind::Overlay => 0.34,
        Kind::Picture => 0.55,
        Kind::Subtitles => 0.74,
        Kind::Voice | Kind::Music | Kind::Effects => 0.66,
    };
    Some([x.clamp(EDGE, 1. - EDGE), y])
}

impl Stands {
    /// So long it takes to get there.
    pub const TAKES: f32 = 0.5;

    pub fn now(&self, now: Instant) -> [f32; 2] {
        let k = now.saturating_duration_since(self.since).as_secs_f32() / Self::TAKES;
        let k = crate::line::cards::smooth(k.min(1.));
        [0, 1].map(|i| self.from[i] + (self.to[i] - self.from[i]) * k)
    }

    pub fn moves(&self, now: Instant) -> bool {
        self.from != self.to
            && now.saturating_duration_since(self.since).as_secs_f32() < Self::TAKES
    }
}

/// Everybody who works on this video right now. Who was not heard of for a
/// long time does not count.
pub fn here(which: &Path, cx: &App) -> Vec<Who> {
    let known = cx.try_global::<AtWork>();
    known.map(|a| a.at(which).map(|h| h.who.clone()).collect()).unwrap_or_default()
}

/// The same with where they are on its card.
pub(crate) fn on_card(which: &Path, cx: &App) -> Vec<(Who, Stands)> {
    let known = cx.try_global::<AtWork>();
    known.map(|a| a.at(which).map(|h| (h.who.clone(), h.at)).collect()).unwrap_or_default()
}

/// `then` is done whenever somebody comes to a video, goes somewhere else on
/// it, or leaves.
pub(crate) fn watch_here<T: 'static>(
    cx: &mut Context<T>,
    then: impl FnMut(&mut T, &mut Context<T>) + 'static,
) -> Subscription {
    cx.default_global::<AtWork>();
    cx.observe_global::<AtWork>(then)
}

/// This chat works on no video any more.
pub(super) fn leaves(chat: &str, cx: &mut App) {
    let mine = |h: &Here| chat_of(&h.who) == Some(chat);
    if cx.try_global::<AtWork>().is_some_and(|a| a.0.values().flatten().any(mine)) {
        let all = &mut cx.global_mut::<AtWork>().0;
        all.values_mut().for_each(|at| at.retain(|h| !mine(h)));
        all.retain(|_, at| !at.is_empty());
    }
}

/// Another name: they work on it still.
pub(crate) fn moved(from: &Path, to: &Path, cx: &mut App) {
    if cx.try_global::<AtWork>().is_some_and(|a| a.0.contains_key(&key(from))) {
        let all = &mut cx.global_mut::<AtWork>().0;
        if let Some(some) = all.remove(&key(from)) {
            all.insert(key(to), some);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::{NoWorld, Rate, run};

    use super::*;

    #[test]
    fn a_card_shows_where_in_the_video_somebody_is() {
        let empty = Arc::new(Video::new("Try", [1920, 1080], Rate::USUAL));
        let text = "title_add \"One\" at=0 length=2 id=one\ntitle_add \"Two\" at=8 length=2 id=two";
        let v = run(&empty, &NoWorld, text).unwrap().video;
        let of = |id: &str| spot(&v, &Id::from(id));
        assert_eq!(of("one"), Some([EDGE, 0.42]));
        assert_eq!(of("two"), Some([1. - EDGE, 0.42]));
        assert_eq!(of("gone"), None);
        // Inside a comp it is where the comp is.
        let v = run(&v, &NoWorld, "comp_make \"Both\" clip=[two]").unwrap().video;
        assert_eq!(spot(&v, &Id::from("two")).map(|s| s[0]), Some(1. - EDGE));
    }

    #[test]
    fn it_glides_from_one_place_to_the_next() {
        let now = Instant::now();
        let one = Stands { from: [0.2, 0.5], to: [0.8, 0.5], since: now };
        assert_eq!((one.now(now), one.moves(now)), ([0.2, 0.5], true));
        let half = one.now(now + Duration::from_millis(250));
        assert!((half[0] - 0.5).abs() < 0.01, "{half:?}");
        let later = now + Duration::from_millis(501);
        assert!((one.now(later)[0] - 0.8).abs() < 1e-5 && !one.moves(later));
    }
}
