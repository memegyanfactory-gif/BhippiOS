//! The little pictures on the shelves and in the settings. At rest each shows
//! the moment that tells the most, under the mouse it plays. They are drawn on
//! what the video itself shows, so one sees what one gets.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_film::ticks;
use bhippi_ui::status::motion;
use bhippi_video::{Clip, Id, Place, TrackId, Video, What};
use gpui::{App, Context, Entity, RenderImage, Task, Window, prelude::*};

use crate::cut::{Cut, made_of};
use crate::line::Line;
use crate::little::{Little, Show, draw};
use crate::thing::cut_near;

/// Between two pictures of a tile that plays.
const EACH: Duration = Duration::from_millis(33);
/// Comps in comps, so deep one looks for a picture.
const DEEP: usize = 6;

/// What a tile shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Comp(Id),
    Title(&'static str),
    /// How subtitles look.
    Words(&'static str),
    Look(&'static str),
    Effect(&'static str),
    Way(&'static str),
}

/// What the others are drawn on.
#[derive(Clone)]
pub struct Base {
    one: Show,
    /// Before and after a cut.
    two: [Show; 2],
}

impl Default for Base {
    fn default() -> Self {
        Self { one: Show::Evening, two: [Show::Evening, Show::Night] }
    }
}

impl Base {
    fn is(&self, other: &Self) -> bool {
        self.one.is(&other.one) && self.two.iter().zip(&other.two).all(|(a, b)| a.is(b))
    }
}

/// Which part of a little video a tile shows, in pictures.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Part {
    /// At rest.
    still: f64,
    /// While it plays: from here on, so long, and then again. 0: it does not.
    from: f64,
    long: f64,
}

/// How a tile is made.
enum Recipe {
    /// By these commands, on these pictures.
    Tried(String, Vec<Show>),
    /// The same from close by: so many times as large, around this point.
    Near(String, Vec<Show>, f32, [f32; 2]),
    Comp(Arc<Video>, Id, Vec<(Id, Show)>),
}

#[derive(Default)]
struct Tile {
    little: Option<Arc<Little>>,
    part: Part,
    /// For which base it was drawn, and how large.
    of: Option<(u64, [u32; 2])>,
    still: Option<Arc<RenderImage>>,
    moves: Option<Arc<RenderImage>>,
    coming: Option<Task<()>>,
}

/// The one under the mouse.
struct Live {
    key: Key,
    since: Instant,
    /// How far along it the mouse is, where that says which moment is meant.
    along: Option<f32>,
    turns: Option<Task<()>>,
}

pub struct Tiles {
    cut: Entity<Cut>,
    base: Base,
    /// Counts what they are drawn on.
    version: u64,
    /// What each comp is made of by now.
    comps: HashMap<Id, u64>,
    all: HashMap<Key, Tile>,
    live: Option<Live>,
    /// Nobody shows them any more.
    old: Vec<Arc<RenderImage>>,
}

impl Tiles {
    pub fn new(cut: Entity<Cut>, cx: &mut Context<Self>) -> Self {
        // They leave the graphics card with it.
        cx.on_release(|this, cx| {
            let all = this.all.drain().flat_map(|(_, t)| [t.still, t.moves]).flatten();
            all.chain(this.old.drain(..)).for_each(|i| cx.drop_image(i, None));
        })
        .detach();
        Self {
            cut,
            base: Base::default(),
            version: 0,
            comps: HashMap::new(),
            all: HashMap::new(),
            live: None,
            old: Vec::new(),
        }
    }

    /// Whoever shows them is about to be drawn: pictures that were taken away
    /// leave the graphics card.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for image in self.old.drain(..) {
            cx.drop_image(image, Some(window));
        }
    }

    pub fn is_live(&self, key: &Key) -> bool {
        self.live.as_ref().is_some_and(|l| l.key == *key)
    }

    /// How far along it the mouse is.
    pub fn along(&self, key: &Key) -> Option<f32> {
        self.live.as_ref().filter(|l| l.key == *key)?.along
    }

    /// For trials: how many there are, and how many are drawn.
    pub fn count(&self) -> [usize; 2] {
        let done = |t: &&Tile| t.still.is_some() && t.coming.is_none();
        [self.all.len(), self.all.values().filter(done).count()]
    }

    /// Which moment the live one shows now.
    fn now(&self) -> Option<(Arc<Little>, f64, [u32; 2])> {
        let live = self.live.as_ref()?;
        let tile = self.all.get(&live.key)?;
        let little = tile.little.clone()?;
        let (_, size) = tile.of?;
        let p = tile.part;
        let at = match live.along {
            Some(along) => p.from + f64::from(along) * p.long,
            None if p.long > 0.0 => {
                let gone = live.since.elapsed().as_secs_f64() * 30.0;
                moment(&live.key, p, gone)
            }
            None => return None,
        };
        Some((little, at, size))
    }
}

/// Which picture shows after so many. From one clip to the next there is a
/// little time before and after.
fn moment(key: &Key, p: Part, gone: f64) -> f64 {
    if !matches!(key, Key::Way(_)) {
        return p.from + gone % p.long;
    }
    const BEFORE: f64 = 8.0;
    const AFTER: f64 = 10.0;
    let at = gone % (p.long + BEFORE + AFTER) - BEFORE;
    p.from + at.clamp(-2.0, p.long + 2.0)
}

/// What an effect gets for its tile, so that one sees it on a small picture.
fn strength(id: &str) -> &'static str {
    match id {
        "blur" => "amount=0.9",
        "grain" => "amount=0.8",
        "spot" => "amount=1 x=0.62 y=0.45 radius=0.4",
        "wave" => "amount=0.6",
        "green_screen" => "amount=0.5",
        // These have no strength.
        "mirror" | "flip" | "bars" | "posterise" => "",
        _ => "amount=1",
    }
}

/// What is too fine to be seen on a small picture is shown from close by: so
/// many times as large, around this point.
fn close(id: &str) -> Option<(f32, [f32; 2])> {
    match id {
        "sharpen" => Some((2.4, [0.5, 0.5])),
        "grain" => Some((1.8, [0.5, 0.5])),
        // The colours part at the sides, not in the middle.
        "split" => Some((1.8, [0.0, 0.5])),
        _ => None,
    }
}

/// What a tile is made of, and what it shows.
fn recipe(key: &Key, base: &Base) -> Option<(Recipe, Part)> {
    let one = || vec![base.one.clone()];
    let still = Part::default();
    let ground = "clip_add source=a at=0 length=300f id=x";
    Some(match key {
        Key::Comp(_) => return None,
        Key::Title(style) => {
            // The page of the plan shows these words.
            let (text, more) = match *style {
                "fade" => ("Fade", ""),
                "rise" => ("Rise", ""),
                "track" => ("TRACK", ""),
                "type" => ("type_", ""),
                "lower" => ("Name", " x=0.14 sub=\"What they do\""),
                "pop" => ("Pop!", ""),
                _ => ("Still", ""),
            };
            let text = format!(
                "{ground} blur=0.35 light=-1.5\n\
                 title_add text=\"{text}\" style={style} at=0 length=95f size=24 y=0.5{more}"
            );
            (Recipe::Tried(text, one()), Part { still: 45.0, from: 0.0, long: 95.0 })
        }
        Key::Words(style) => {
            let words = if *style == "big" { "by canoe" } else { "at dusk, by canoe" };
            let text = format!(
                "{ground} light=-0.5\nsubtitles_style style={style}\n\
                 subtitle_add text=\"{words}\" at=0 length=60f"
            );
            // Only the lower part, where the words are.
            let how = Recipe::Near(text, one(), 1.7, [0.5, 1.0]);
            (how, Part { still: 20.0, from: 0.0, long: 60.0 })
        }
        Key::Look(look) => (Recipe::Tried(format!("{ground} look={look} amount=1"), one()), still),
        Key::Effect(id) => {
            let much = strength(id);
            let moves = matches!(*id, "grain" | "leak" | "shake" | "wave");
            let part = Part { still: 7.0, from: 0.0, long: if moves { 240.0 } else { 0.0 } };
            if *id == "green_screen" {
                let text = format!(
                    "{ground}\nclip_add source=b at=0 length=300f id=y track=overlay\n\
                     effect_add clip=y kind={id} {much}"
                );
                (Recipe::Tried(text, vec![base.one.clone(), Show::Green]), part)
            } else {
                let text = format!("{ground}\neffect_add clip=x kind={id} {much}");
                let how = match close(id) {
                    Some((times, at)) => Recipe::Near(text, one(), times, at),
                    None => Recipe::Tried(text, one()),
                };
                (how, part)
            }
        }
        Key::Way(way) => {
            let text = format!(
                "clip_add source=a at=0 length=60f id=x\n\
                 clip_add source=b at=60f length=60f id=y\n\
                 transition_add after=x kind={way} length=34f"
            );
            // In the middle of a dip there is nothing to be seen.
            let still = if *way == "dip" { 0.3 } else { 0.46 };
            let part = Part { still: 43.0 + 34.0 * still, from: 43.0, long: 34.0 };
            (Recipe::Tried(text, base.two.to_vec()), part)
        }
    })
}

impl Recipe {
    fn make(self) -> Option<Arc<Little>> {
        match self {
            Self::Tried(text, shows) => Little::tried(&text, shows),
            Self::Near(text, shows, times, at) => {
                Some(Little::tried(&text, shows)?.near(times, at))
            }
            Self::Comp(video, id, shows) => Some(Little::of(video, Some(id), shows)),
        }
    }
}

/// What is seen of a place at this moment, as one of a film's pictures.
fn picture_at(cut: &Cut, place: &Place, at: i64, deep: usize) -> Option<Show> {
    let main = place.track(TrackId::PICTURE).into_iter();
    let others = place.tracks.iter().filter(|t| t.id.kind.is_picture() && !t.head.hidden);
    let clips = main.chain(others).filter_map(|t| t.hit(at));
    clips.filter(|c| !c.is_text()).find_map(|c| shows(cut, c, at, deep))
}

/// What one clip shows at this moment.
fn shows(cut: &Cut, clip: &Clip, at: i64, deep: usize) -> Option<Show> {
    let video = cut.video();
    let own = clip.source_at((at - clip.at) as f64);
    match &clip.what {
        What::Source(id) => {
            let reel = &cut.footage(id)?.reel;
            let strip = reel.all.as_ref().or(reel.look.as_ref())?;
            let i = strip.shown(ticks::begin(own as i64, video.rate));
            Some(Show::One(strip.clone(), i))
        }
        What::Comp(id) if deep > 0 => picture_at(cut, &video.comp(id)?.place, own as i64, deep - 1),
        _ => None,
    }
}

/// The moment that tells the most of a comp: a little before its middle, or
/// where its words can be read.
fn best_moment(place: &Place) -> f64 {
    let seen = |c: &&Arc<bhippi_video::Clip>| !c.is_text() && c.what != What::Layer;
    let clips = || place.clips().filter(|(t, _)| t.kind.is_picture()).map(|(_, c)| c);
    if clips().any(|c| seen(&c)) {
        return place.end() as f64 * 0.4;
    }
    let longest = place.clips().map(|(_, c)| c).max_by_key(|c| c.length);
    longest.map_or(0.0, |c| c.at as f64 + c.length as f64 * 0.6)
}

impl Base {
    /// What the video shows where the playhead is, and at the cut next to it.
    pub fn here(line: &Line, cx: &App) -> Self {
        let cut = line.cut().read(cx);
        let (place, needle) = (line.place(), line.needle());
        let shown = |at: i64| picture_at(cut, place, at, DEEP);
        // Where there is nothing, the first picture there is.
        let first = || {
            let main = place.track(TrackId::PICTURE)?;
            main.clips.iter().find_map(|c| shown(c.at + c.length / 3))
        };
        let usual = Base::default();
        let one = shown(needle).or_else(first).unwrap_or(usual.one);
        let two = place.track(TrackId::PICTURE).and_then(|main| {
            let (_, at) = cut_near(main, needle as f64)?;
            Some([shown(at - 10)?, shown(at + 12)?])
        });
        // With only one picture it goes on to the evening.
        let alone = || match &one {
            Show::Evening => usual.two.clone(),
            some => [some.clone(), Show::Night],
        };
        Self { two: two.unwrap_or_else(alone), one }
    }

    /// What this clip alone shows, at the playhead or in its middle.
    pub fn of(line: &Line, clip: &Clip, cx: &App) -> Self {
        let cut = line.cut().read(cx);
        let within = clip.at..clip.end();
        let own = Some(line.needle()).filter(|at| within.contains(at));
        let at = own.unwrap_or(clip.at + clip.length / 2);
        let one = shows(cut, clip, at, DEEP);
        Self { one: one.unwrap_or(Show::Evening), ..Self::default() }
    }

    /// The last of one clip and the first of the next.
    pub fn between(line: &Line, clips: [&Clip; 2], cx: &App) -> Self {
        let cut = line.cut().read(cx);
        let usual = Self::default();
        let [a, b] = clips;
        let a = shows(cut, a, (a.end() - 8).max(a.at), DEEP);
        let b = shows(cut, b, (b.at + 10).min(b.end() - 1), DEEP);
        let [evening, night] = usual.two;
        Self { one: usual.one, two: [a.unwrap_or(evening), b.unwrap_or(night)] }
    }
}

impl Tiles {
    /// They are drawn on this from now on.
    pub fn stand_on(&mut self, new: Base, cx: &mut Context<Self>) {
        if !new.is(&self.base) {
            self.base = new;
            self.version += 1;
            cx.notify();
        }
    }

    /// The comps were changed, or their films can be seen now.
    pub fn count_comps(&mut self, cx: &App) {
        let cut = self.cut.read(cx);
        let video = cut.video();
        let count = |id: &Id| {
            use std::hash::{DefaultHasher, Hash as _, Hasher as _};
            let [comps, films] = made_of(video, id);
            let mut all = DefaultHasher::new();
            for c in comps.iter().filter_map(|c| video.comp(c)) {
                (std::ptr::from_ref(&c.place) as usize).hash(&mut all);
            }
            for f in films {
                cut.footage(f).is_some_and(|f| f.reel.look.is_some()).hash(&mut all);
            }
            all.finish()
        };
        self.comps = video.comps.iter().map(|c| (c.id.clone(), count(&c.id))).collect();
        let there = &self.comps;
        let gone: Vec<Key> = self
            .all
            .keys()
            .filter(|k| matches!(k, Key::Comp(id) if !there.contains_key(id)))
            .cloned()
            .collect();
        for key in gone {
            let tile = self.all.remove(&key).unwrap_or_default();
            self.old.extend(tile.still.into_iter().chain(tile.moves));
        }
    }

    fn recipe(&self, key: &Key, cx: &App) -> Option<(Recipe, Part)> {
        let Key::Comp(id) = key else { return recipe(key, &self.base) };
        let cut = self.cut.read(cx);
        let video = cut.video();
        let place = &video.comp(id)?.place;
        let [_, films] = made_of(video, id);
        let shows = films.into_iter().filter_map(|id| {
            let reel = &cut.footage(id)?.reel;
            // All of it passes in a moment: a few pictures of it do.
            let strip = reel.look.as_ref().or(reel.all.as_ref())?;
            Some((id.clone(), Show::Film(strip.clone())))
        });
        let part =
            Part { still: best_moment(place), from: 0.0, long: (place.end() - 1).max(1) as f64 };
        Some((Recipe::Comp(video.clone(), id.clone(), shows.collect()), part))
    }

    /// The picture of a tile. One that is not there yet is drawn, and comes
    /// later; an older one stays until then.
    pub fn tile(
        &mut self,
        key: &Key,
        size: [u32; 2],
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let version = match key {
            Key::Comp(id) => self.comps.get(id).copied()?,
            _ => self.version,
        };
        let of = Some((version, size));
        if self.all.get(key).is_none_or(|t| t.of != of) {
            let how = self.recipe(key, cx);
            let part = how.as_ref().map(|h| h.1).unwrap_or_default();
            let coming = how.map(|(how, _)| self.draw_tile(key.clone(), how, part.still, size, cx));
            let tile = self.all.entry(key.clone()).or_default();
            (tile.of, tile.part, tile.coming) = (of, part, coming);
        }
        let tile = self.all.get(key)?;
        tile.moves.clone().or_else(|| tile.still.clone())
    }

    fn draw_tile(
        &self,
        key: Key,
        how: Recipe,
        at: f64,
        size: [u32; 2],
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let make = cx.background_spawn(async move { how.make() });
        cx.spawn(async move |this, cx| {
            let little = make.await;
            let image = match &little {
                Some(l) => draw(l.clone(), at, size).await,
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                let Some(tile) = this.all.get_mut(&key) else { return };
                tile.little = little;
                if image.is_some() {
                    this.old.extend(std::mem::replace(&mut tile.still, image));
                }
                tile.coming = None;
                cx.notify();
                // The mouse was faster.
                if this.is_live(&key) {
                    this.turn(cx);
                }
            });
        })
    }

    // ------------------------------------------------------- under the mouse

    /// The mouse came onto a tile, or left it. `along`: it is one that is
    /// looked through by moving over it.
    pub fn over(&mut self, key: &Key, along: Option<f32>, cx: &mut Context<Self>) {
        match &mut self.live {
            Some(live) if live.key == *key => {
                if live.along == along {
                    return;
                }
                live.along = along;
            }
            _ => {
                self.leave(cx);
                let since = Instant::now();
                self.live = Some(Live { key: key.clone(), since, along, turns: None });
            }
        }
        self.turn(cx);
        cx.notify();
    }

    pub fn off(&mut self, key: &Key, cx: &mut Context<Self>) {
        if self.is_live(key) {
            self.leave(cx);
        }
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        let Some(live) = self.live.take() else { return };
        if let Some(tile) = self.all.get_mut(&live.key) {
            self.old.extend(tile.moves.take());
        }
        cx.notify();
    }

    /// Draws one after the other as long as there is another one to be seen.
    fn turn(&mut self, cx: &mut Context<Self>) {
        let plays = motion(cx);
        let Some(live) = &mut self.live else { return };
        if live.turns.is_some() || (live.along.is_none() && !plays) {
            return;
        }
        let key = live.key.clone();
        live.turns = Some(cx.spawn(async move |this, cx| {
            let mut last = None;
            loop {
                let next = this.read_with(cx, |this, _| this.now());
                let Some((little, at, size)) = next.ok().flatten().filter(|n| Some(n.1) != last)
                else {
                    break;
                };
                last = Some(at);
                let since = Instant::now();
                let image = draw(little, at, size).await;
                let there = this.update(cx, |this, cx| {
                    let tile = this.all.get_mut(&key);
                    if let (Some(tile), Some(image)) = (tile, image) {
                        this.old.extend(tile.moves.replace(image));
                        cx.notify();
                    }
                });
                if there.is_err() {
                    return;
                }
                let rest = EACH.saturating_sub(since.elapsed()).max(Duration::from_millis(4));
                cx.background_executor().timer(rest).await;
            }
            let _ = this.update(cx, |this, _| {
                if let Some(live) = this.live.as_mut().filter(|l| l.key == key) {
                    live.turns = None;
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use bhippi_video::table::{EFFECTS, LOOKS, SUBTITLES, TITLES, TRANSITIONS};

    use super::*;

    /// Everything on the shelves, but comps.
    fn all() -> Vec<Key> {
        let titles = TITLES.iter().map(|t| Key::Title(t.id));
        let words = SUBTITLES.iter().map(|t| Key::Words(t.id));
        let looks = LOOKS.iter().map(|t| Key::Look(t.id));
        let effects = EFFECTS.iter().map(|t| Key::Effect(t.id));
        let ways = TRANSITIONS.iter().map(|t| Key::Way(t.id));
        titles.chain(words).chain(looks).chain(effects).chain(ways).collect()
    }

    fn drawn(key: &Key, at: Option<f64>) -> Vec<u8> {
        let (how, part) = recipe(key, &Base::default()).unwrap();
        let little = how.make().unwrap_or_else(|| panic!("{key:?} cannot be made"));
        let image = draw(little, at.unwrap_or(part.still), [118, 66]);
        let image = pollster(image).unwrap_or_else(|| panic!("{key:?} cannot be drawn"));
        image.as_bytes(0).unwrap().to_vec()
    }

    /// Waits for it on this thread.
    fn pollster<T>(work: impl Future<Output = T>) -> T {
        use std::task::{Context, Poll, Waker};
        let mut work = std::pin::pin!(work);
        loop {
            if let Poll::Ready(done) = work.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                return done;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn every_tile_shows_something_of_its_own() {
        let mut seen: Vec<(Key, Vec<u8>)> = Vec::new();
        for key in all() {
            // One that changes nothing looks like nothing.
            if matches!(key, Key::Look("none")) {
                continue;
            }
            let image = drawn(&key, None);
            for (other, old) in &seen {
                let off = |(a, b): (&u8, &u8)| usize::from(a.abs_diff(*b) > 6);
                let off: usize = image.iter().zip(old).map(off).sum();
                assert!(off > 60, "{key:?} looks like {other:?}: {off}");
            }
            seen.push((key, image));
        }
        assert!(seen.len() > 35, "{}", seen.len());
    }

    #[test]
    fn what_plays_moves() {
        for key in all() {
            let (_, part) = recipe(&key, &Base::default()).unwrap();
            if part.long == 0.0 {
                continue;
            }
            let [a, b] = [0.3, 0.55].map(|p| drawn(&key, Some(part.from + part.long * p)));
            let moved = a != b;
            // Some come in at once and stand still from then on.
            let stands =
                matches!(key, Key::Title("still" | "fade" | "rise" | "track" | "lower" | "pop"));
            assert!(moved || stands || matches!(key, Key::Words(_)), "{key:?} does not move");
        }
    }

    #[test]
    fn a_way_waits_a_little_before_it_begins_again() {
        let p = Part { still: 0.0, from: 43.0, long: 34.0 };
        let key = Key::Way("push");
        assert_eq!(moment(&key, p, 0.0), 41.0);
        assert_eq!(moment(&key, p, 8.0), 43.0);
        assert_eq!(moment(&key, p, 25.0), 60.0);
        assert_eq!(moment(&key, p, 50.0), 79.0);
        assert_eq!(moment(&key, p, 52.0), 41.0);
        let p = Part { still: 0.0, from: 0.0, long: 95.0 };
        assert_eq!(moment(&Key::Title("rise"), p, 100.0), 5.0);
    }

    #[test]
    fn a_comp_shows_where_there_is_something() {
        let run = |text: &str| {
            let empty = Arc::new(Video::new("t", [960, 540], bhippi_video::Rate::USUAL));
            let done = bhippi_video::run(&empty, &bhippi_video::NoWorld, text).unwrap().video;
            done.comps[0].place.clone()
        };
        let words = "title_add text=Hi at=1 length=2 id=t\ncomp_make name=One clip=t";
        assert_eq!(best_moment(&run(words)), 36.0);
    }
}
