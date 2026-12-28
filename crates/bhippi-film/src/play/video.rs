//! A video that is being made, played while it changes.
//!
//! A few threads draw its pictures side by side, a little ahead of the sound,
//! and keep what they made: the same moment looks the same until something in
//! it is another. What is too much for this computer is drawn smaller before
//! any picture is left out. Where it stands it becomes sharp, and what comes
//! next is made ready.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use bhippi_video::doc::{Id, Source, Video};
use bhippi_video::heard::Ear;
use bhippi_video::patch::Patch;
use bhippi_video::seen::{Eye, Seen};
use bhippi_video::time::Rate;
use bhippi_video::{file, json};

use super::feed::{Sounds, Tell};
use super::{All, Image, Made, Opened, Player, Rank, State, makers, thread, within};
use crate::draw::words::letters;
use crate::draw::{Painter, Sheet, asked};
use crate::kept::Kept;
use crate::mix::{Mixer, Next};
use crate::picture::Small;
use crate::reader::{By, Facts, Kind, SoundFacts};
use crate::sound::{RATE, Stereo};
use crate::stock::{Stock, Want};
use crate::talk::{Say, Trouble};
use crate::team::{self, Team};
use crate::ticks::{self, SECOND};

mod early;
pub(super) mod hand;

use hand::{Hand, Ways, Who};

/// So many pictures are ready before their moment.
const AHEAD: usize = 12;
/// When nobody touched it for so long, it becomes sharp.
const REST: i64 = SECOND * 3 / 20;
/// Longer than so many seconds for one picture, and dragging shows a smaller
/// one first.
const HEAVY: f64 = 0.028;
/// While it plays, files themselves are read as long as all that are seen at
/// one moment have no more pixels a second than this: eight in Full HD. A
/// graphics card reads about twice as many.
const FINE: f64 = 248.0 * 1_920.0 * 1_080.0;
/// But none that is larger than this. To open one in 4K takes the card a
/// tenth of a second and more, and all that is drawn waits for it.
const LARGE: f64 = 2_000.0 * 1_200.0;
/// A picture that is due sooner than this is taken as it is there.
const DUE: i64 = SECOND / 8;
/// When so many of them are, it is the files that take too long. Each one that
/// is made in time makes good for a third of one.
const SHORT: u32 = 15 * 3;
/// So many of those that come next are made before the one that is seen
/// becomes sharp: then playing begins at once.
const FIRST: i64 = 6;
/// The line of ready pictures is told this often at most, in seconds.
const TOLD: f64 = 0.2;
/// So many pictures are remembered as once ready.
const ONCE: usize = 4_000;

/// Bytes for finished pictures: 512 MB, on a small computer less.
pub(super) fn room() -> usize {
    let all = bhippi_governor::physical_memory().unwrap_or(16 << 30);
    (all / 32).clamp(128 << 20, 512 << 20) as usize
}

/// So many threads draw: others want to work too.
fn hands() -> usize {
    static HANDS: OnceLock<usize> = OnceLock::new();
    let count = || std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 4);
    *HANDS.get_or_init(count)
}

/// So many help each of them: all cores but half, together.
fn helpers() -> usize {
    let all = std::thread::available_parallelism().map_or(1, |n| n.get());
    (all / 2 / hands()).saturating_sub(1).min(3)
}

/// A picture of a file: which file, when in it, and how large it is seen.
type Need = (Arc<Source>, f64, [f64; 2]);

/// One version of the video, or of one of its comps.
pub(super) struct Cut {
    eye: Arc<Eye>,
    comp: Option<Id>,
    stock: Arc<Stock>,
    size: [u32; 2],
    rate: Rate,
    /// How many pictures it has.
    count: i64,
    /// What all of its pictures have in common.
    look: u64,
}

/// A finished picture: what it shows, its size, and whether the files
/// themselves were looked at.
pub(super) type Key = (u64, [u32; 2], bool);

#[derive(Clone)]
pub(super) struct Drawn {
    sheet: Arc<Sheet>,
    /// The files have more to show than is seen here.
    small: bool,
    /// And they can be read fast enough to play it like that.
    better: bool,
}

/// A video that is drawn, and how far that has come.
#[derive(Default)]
pub(super) struct Drawing {
    pub cut: Option<Arc<Cut>>,
    /// The video as text, and how often it changed since it was opened.
    text: String,
    version: u64,
    /// Where the mixer finds another version.
    next: Arc<Next>,
    /// What was begun for the moment it stands at.
    taken: BTreeSet<(i64, [u32; 2], Want)>,
    /// So many are being made for the run.
    making: usize,
    /// At the moment it stands at the files have more to show.
    small: bool,
    /// It was made from them.
    sharp: bool,
    /// Smaller ones while it plays: full ones take too long.
    less: bool,
    /// Seconds that each of the last ones took, or would have in full size.
    costs: VecDeque<f64>,
    /// How short of time this run is with the files themselves.
    pub short: u32,
    /// Which of the two who can draw is the faster one.
    ways: Ways,
    /// Which pictures are ready, and what they show.
    line: BTreeMap<i64, u64>,
    /// These may be ready or not: something changed since.
    doubt: BTreeSet<i64>,
    /// All that were ready at some time, for each comp. After a step back
    /// they may be again.
    once: HashMap<Option<Id>, BTreeSet<i64>>,
    /// For pictures of this size, with so many files known.
    known: ([u32; 2], u64),
    /// Somebody looks which of them are.
    checking: bool,
    told: Option<Instant>,
    untold: bool,
    /// Nothing takes less time than this.
    #[cfg(test)]
    least: f64,
}

/// Something for one thread to do.
enum Work {
    Show(Wanted),
    /// This one will be needed soon.
    Keep(i64, [u32; 2], Want),
    /// Which of these are ready?
    Check(BTreeSet<i64>, [u32; 2]),
}

/// A picture for the screen.
struct Wanted {
    f: i64,
    /// From when to when it is seen in the run.
    span: [i64; 2],
    size: [u32; 2],
    want: Want,
    plays: bool,
    /// The moment is being dragged: later than wanted is better than never.
    drag: bool,
}

impl Cut {
    fn new(eye: Arc<Eye>, comp: Option<&str>, stock: Arc<Stock>) -> Self {
        let video = eye.video();
        let comp = comp.and_then(|c| eye.comp(c)).cloned();
        let count = comp.as_ref().map_or(&video.main, |c| &c.place).end();
        let (size, rate) = (video.size, video.rate);
        let mut h = DefaultHasher::new();
        (size, rate.parts(), &video.background).hash(&mut h);
        Self { comp: comp.map(|c| c.id.clone()), stock, size, rate, count, look: h.finish(), eye }
    }

    pub fn time(&self, f: usize) -> i64 {
        ticks::begin((f as i64).clamp(0, self.last()), self.rate)
    }

    fn last(&self) -> i64 {
        (self.count - 1).max(0)
    }

    /// Which picture is seen at this moment, when it begins and when the next
    /// one does.
    pub fn place(&self, at: i64) -> (usize, i64, i64) {
        let f = ticks::picture(at, self.rate).clamp(0, self.last());
        let next = if f < self.last() { ticks::begin(f + 1, self.rate) } else { i64::MAX };
        (f as usize, ticks::begin(f, self.rate), next)
    }

    /// The same as of a film.
    fn facts(&self) -> Facts {
        Facts {
            kind: Kind::Film,
            size: self.size,
            rate: self.rate.per_second(),
            uneven: false,
            pictures: Some(self.count.max(0) as u32),
            end: ticks::begin(self.count.max(0), self.rate),
            codec: String::new(),
            bits: 8,
            sound: Some(SoundFacts { codec: String::new(), rate: RATE, channels: 2 }),
            by: By::Bhippi,
        }
    }

    fn ear(&self) -> Arc<Ear> {
        Arc::new(Ear::new(self.eye.clone(), self.comp.as_deref()))
    }

    /// All pictures of files that are seen here.
    fn needs(&self, seen: &Seen, size: [u32; 2]) -> Vec<Need> {
        let mut all = Vec::new();
        asked(self.eye.video(), seen, size, &mut |s, at, need| all.push((s.clone(), at, need)));
        all
    }

    /// Those of them for which the files have more to show than their copies.
    /// None when it is too much to read all of it while it plays: a picture
    /// that is sharp here and not there would look odd.
    fn fine(&self, needs: &[Need]) -> Vec<Need> {
        let view = self.stock.view(self.rate, Want::Fine, true, &|| false);
        let more = |(s, _, need): &&Need| view.more(s, *need).map(|n| n as f64);
        let all: Vec<(&Need, f64)> = needs.iter().filter_map(|n| Some((n, more(&n)?))).collect();
        let rate = self.rate.per_second().min(makers::MOST);
        let small = all.iter().all(|(_, more)| *more <= LARGE);
        let fits = small && all.iter().map(|(_, more)| more).sum::<f64>() * rate <= FINE;
        all.into_iter().filter(|_| fits).map(|(n, _)| n.clone()).collect()
    }

    /// What this picture shows.
    fn mark(&self, f: i64) -> u64 {
        let seen = self.eye.seen(self.comp.as_deref(), f as f64, &*self.stock);
        let mut h = DefaultHasher::new();
        (self.look, self.stock.mark(&seen)).hash(&mut h);
        h.finish()
    }

    /// This moment as large as the video is, from the files themselves.
    pub fn best(&self, at: i64) -> Small {
        let f = self.place(at).0;
        let seen = self.eye.seen(self.comp.as_deref(), f as f64, &*self.stock);
        let mut view = self.stock.view(self.rate, Want::Own, false, &|| false);
        let sheet = Painter::default().draw(self.eye.video(), &seen, self.size, &mut view);
        Small { size: sheet.size, bgra: sheet.bgra.clone(), clear: sheet.clear }
    }
}

impl Sounds for Mixer {
    fn read(&mut self, from: i64, out: &mut [Stereo]) {
        Mixer::read(self, from, out);
    }
}

/// The video this text describes.
fn read(text: &str) -> Result<Arc<Video>, Trouble> {
    file::read(text).map(|r| Arc::new(r.video)).map_err(|e| Trouble {
        code: "not_a_video".into(),
        message: format!("This is not a video Bhippi can read. {e}"),
        fix: "Take back the last change, or open an earlier version of it.".into(),
    })
}

/// All that is said when a video is opened.
pub(super) struct Whole {
    pub film: u64,
    pub text: String,
    pub base: PathBuf,
    pub copies: Option<PathBuf>,
    pub comp: Option<String>,
    pub at: i64,
    pub without: Vec<PathBuf>,
}

impl Player {
    pub(super) fn video(&self, w: Whole) {
        let all = &*self.all;
        let video = read(&w.text);
        let mut s = all.lock();
        s.close(all);
        s.film = Some(Arc::new(Opened { number: w.film, path: w.base.clone(), entry: None }));
        // There is nothing to do for the thread that reads films.
        s.broken = true;
        let video = match video {
            Ok(v) => v,
            Err(e) => {
                drop(s);
                return all.tell(w.film, Say::Failed { error: e });
            }
        };
        let (own, film) = (Arc::downgrade(&self.all), w.film);
        let reads = Box::new(move |files: &[PathBuf]| {
            if let Some(all) = own.upgrade() {
                all.tell(film, Say::Reads { files: files.into() });
            }
        });
        let stock = Arc::new(Stock::new(&w.base, w.copies.as_deref(), &w.without, reads));
        stock.soon(video.sources.iter());
        let cut = Arc::new(Cut::new(Arc::new(Eye::new(video)), w.comp.as_deref(), stock));
        let facts = cut.facts();
        let mixer = Mixer::new(cut.ear(), cut.stock.reels(), s.draw.next.clone());
        s.facts = Some(facts.clone());
        (s.draw.text, s.draw.cut) = (w.text, Some(cut));
        let at = w.at.clamp(0, s.end());
        s.stand(all, at);
        drop(s);
        all.feeder.tell(Tell::Source(Some(Box::new(mixer))));
        all.tell(w.film, Say::Opened { facts, copy: true });
        self.hands();
    }

    /// The threads that draw, from the first video on.
    fn hands(&self) {
        let mut threads = lock(&self.threads);
        // Those that every player has.
        if threads.len() > 3 {
            return;
        }
        threads.extend(thread("letters", letters::warm));
        let all = self.all.clone();
        threads.extend(thread("card", move || all.cards.open()));
        let all = self.all.clone();
        threads.extend(thread("early", move || early::open(&all)));
        threads.extend((0..hands()).filter_map(|_| {
            let all = self.all.clone();
            thread("draw", move || draw(&all))
        }));
    }

    /// The text of the video changed like this, one after the other. After
    /// them it has the number `version`.
    pub fn change(&self, version: u64, patches: &[String]) {
        let all = &*self.all;
        let mut s = all.lock();
        let Some(cut) = s.draw.cut.clone() else { return };
        let (film, old) = (s.number(), std::mem::take(&mut s.draw.text));
        let fits = s.draw.version + patches.len() as u64 == version;
        drop(s);
        let one = |text: String, patch: &String| {
            Patch::read(&json::read(patch).ok()?).and_then(|p| p.apply(&text))
        };
        let Some(text) = fits.then(|| patches.iter().try_fold(old, one)).flatten() else {
            // Whoever changes it says all of it once more.
            return all.tell(film, Say::Behind);
        };
        let video = read(&text);
        let mut s = all.lock();
        (s.draw.text, s.draw.version) = (text, version);
        match video {
            Ok(v) => {
                cut.stock.soon(v.sources.iter());
                let eye = Arc::new(Eye::new(v));
                s.renew(all, Cut::new(eye, cut.comp.as_deref(), cut.stock.clone()));
            }
            Err(e) => {
                // What was seen so far stays.
                drop(s);
                all.tell(film, Say::Failed { error: e });
            }
        }
        all.bell.notify_all();
    }

    /// Another comp of it, or its main timeline.
    pub(super) fn comp(&self, comp: Option<&str>, at: i64) {
        let all = &*self.all;
        let mut s = all.lock();
        let Some(cut) = s.draw.cut.clone() else { return };
        (s.soon, s.drag) = (false, false);
        s.stand(all, 0);
        s.renew(all, Cut::new(cut.eye.clone(), comp, cut.stock.clone()));
        let at = at.clamp(0, s.end());
        s.stand(all, at);
        let film = s.number();
        drop(s);
        all.tell(film, Say::Playing { on: false, at });
    }

    /// Files are other ones now, or their copies are further.
    pub(super) fn files(&self, path: Option<&Path>) {
        let all = &*self.all;
        let Some(cut) = all.lock().draw.cut.clone() else { return };
        // Closing files takes its time, and nobody is to wait for that.
        cut.stock.again(path);
        let (eye, stock) = (cut.eye.clone(), cut.stock.clone());
        let cut = Cut::new(eye, cut.comp.as_deref(), stock);
        all.lock().renew(all, cut);
    }
}

impl State {
    /// Another version of the video. What was made of the one before is seen
    /// until there is something better.
    fn renew(&mut self, all: &All, cut: Cut) {
        let facts = cut.facts();
        match &mut self.run {
            Some(run) => run.end = facts.end,
            None => self.at = self.at.min(facts.end),
        }
        self.facts = Some(facts);
        self.draw.next.put(cut.ear());
        self.draw.cut = Some(Arc::new(cut));
        self.draw.doubt_all();
        self.redraw(all);
    }

    /// Everything that is seen from now on is to be made once more.
    fn redraw(&mut self, all: &All) {
        self.order += 1;
        self.draw.anew();
        self.moved = all.clock.time.now();
        if self.run.is_some() {
            self.next = all.clock.now();
        }
    }

    /// There is more room for the picture now, or less.
    pub(super) fn resized(&mut self, all: &All) {
        if let Some(cut) = &self.draw.cut
            && self.draw.known.0 != within(cut.size, self.room)
        {
            self.redraw(all);
        }
    }

    /// The next thing to do, or how long there is none.
    fn work(&mut self, all: &All, now: i64) -> Result<Work, Option<i64>> {
        let Some(cut) = self.draw.cut.clone() else { return Err(None) };
        let full = within(cut.size, self.room);
        let known = (full, cut.stock.opened());
        if self.draw.known != known {
            self.draw.known = known;
            self.draw.doubt_all();
        }
        let rests = all.clock.time.now() - self.moved;
        let Some(run) = self.run else { return self.standing(&cut, full, rests) };
        let waiting = self.ready.iter().filter(|m| m.order == self.order).count();
        if waiting + self.draw.making >= AHEAD {
            let check = if rests >= REST { self.draw.check(full) } else { None };
            return check.ok_or(None);
        }
        // All hands together have so long for each.
        let long = hands() as f64 / (cut.rate.per_second() * run.speed.abs()).min(makers::MOST);
        let cost = self.draw.cost();
        // Not to and fro between the two.
        self.draw.less = cost > long * if self.draw.less { 0.5 } else { 0.8 };
        let cost = if self.draw.less { cost / self.draw.ways.smaller() } else { cost };
        let mut next = self.along(run, now).ok_or(None)?;
        if cost > 0.02 && !self.draw.has(next.i) {
            // Begun for a later moment, or it is over before it is there.
            let lead = (cost * SECOND as f64 * run.speed) as i64;
            next = self.along(run, now + lead).ok_or(None)?;
        }
        self.next = next.then;
        let small = self.draw.less && !self.draw.has(next.i);
        let mut fine = self.fine(run.speed);
        if fine && next.from.saturating_sub(now) > DUE {
            self.draw.short = self.draw.short.saturating_sub(1);
        } else if fine {
            self.draw.short += 3;
            // The files themselves are too slow for this. Their copies are not.
            self.tired |= self.draw.short > SHORT;
            fine = false;
        }
        self.draw.making += 1;
        Ok(Work::Show(Wanted {
            f: next.i as i64,
            span: [next.from, next.to],
            size: if small { half(full) } else { full },
            want: if fine { Want::Fine } else { Want::Right },
            plays: true,
            drag: false,
        }))
    }

    /// Whether files themselves are read while it plays at this speed.
    fn fine(&self, speed: f64) -> bool {
        let free = !self.tired && !self.draw.less && !self.draw.ways.is_plain();
        free && (0.0..=1.0).contains(&speed)
    }

    /// What there is to do while it stands: this moment, then a few of the
    /// ones after it, then this moment as sharp as can be, and then the rest.
    fn standing(&mut self, cut: &Cut, full: [u32; 2], rests: i64) -> Result<Work, Option<i64>> {
        let (f, drag) = (cut.place(self.at).0 as i64, self.drag);
        let d = &mut self.draw;
        let show = |d: &mut Drawing, size, want| {
            let span = [0, i64::MAX];
            let new = d.taken.insert((f, size, want));
            new.then_some(Work::Show(Wanted { f, span, size, want, plays: false, drag }))
        };
        let quick = drag && rests < REST;
        let first = if quick {
            let heavy = d.costs.len() > 2 && d.cost() > HEAVY;
            show(d, if heavy { half(full) } else { full }, Want::Close)
        } else {
            show(d, full, Want::Right)
        };
        if let Some(w) = first {
            return Ok(w);
        }
        if rests < REST {
            return Err(Some(REST - rests));
        }
        let keep = |d: &mut Drawing, far: i64, want| {
            let new = |f: &i64| {
                let there = want == Want::Right && d.line.contains_key(f);
                !there && !d.taken.contains(&(*f, full, want))
            };
            let next = (f + 1..cut.count.min(f + 1 + far)).find(new)?;
            d.taken.insert((next, full, want));
            Some(Work::Keep(next, full, want))
        };
        if !drag && let Some(w) = keep(d, FIRST, Want::Right) {
            return Ok(w);
        }
        if d.small
            && let Some(w) = show(d, full, Want::Sharp)
        {
            return Ok(w);
        }
        if let Some(w) = d.check(full) {
            return Ok(w);
        }
        if drag {
            return Err(None);
        }
        // Where it is too much for this computer, as far as there is room for
        // it: then it plays from there.
        let bytes = full[0] as usize * full[1] as usize * 4;
        let heavy = d.cost() * cut.rate.per_second() > hands() as f64 * 0.5;
        let far = if heavy { (room() / 2 / bytes).max(AHEAD) } else { AHEAD };
        if let Some(w) = keep(d, far as i64, Want::Right) {
            return Ok(w);
        }
        // The files are open here now. So it is sharp from the first picture on
        // when it plays.
        let sharp = d.sharp.then(|| keep(d, AHEAD as i64, Want::Fine)).flatten();
        sharp.ok_or(None)
    }

    fn is_cut(&self, cut: &Arc<Cut>) -> bool {
        self.draw.cut.as_ref().is_some_and(|c| Arc::ptr_eq(c, cut))
    }
}

/// A quarter of the pixels.
fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|n| n.div_ceil(2))
}

impl Drawing {
    /// Nothing is begun for the moment it is at now.
    pub fn anew(&mut self) {
        self.taken.clear();
        (self.making, self.small, self.sharp) = (0, false, false);
    }

    fn doubt_all(&mut self) {
        let comp = self.cut.as_ref().and_then(|c| c.comp.clone());
        let once = self.once.entry(comp).or_default();
        if once.len() > ONCE {
            *once = self.line.keys().copied().collect();
        }
        self.doubt = once.clone();
        self.line.clear();
        (self.untold, self.checking) = (true, false);
    }

    fn check(&mut self, size: [u32; 2]) -> Option<Work> {
        if self.doubt.is_empty() {
            return None;
        }
        self.checking = true;
        Some(Work::Check(std::mem::take(&mut self.doubt), size))
    }

    /// Seconds for a picture in full size.
    fn cost(&self) -> f64 {
        hand::usual(&self.costs).unwrap_or(0.0)
    }

    fn took(&mut self, seconds: f64) {
        #[cfg(test)]
        let seconds = seconds.max(self.least);
        hand::noted(&mut self.costs, seconds);
    }

    /// Whether this one is ready in full size.
    fn has(&self, f: usize) -> bool {
        self.line.contains_key(&(f as i64))
    }

    /// This one is ready.
    fn there(&mut self, f: i64, mark: u64) {
        self.untold |= self.line.insert(f, mark).is_none();
        let comp = self.cut.as_ref().and_then(|c| c.comp.clone());
        self.once.entry(comp).or_default().insert(f);
    }

    /// Whether there is something to tell of the line.
    fn news(&self, idle: bool) -> bool {
        let long = self.told.is_none_or(|t| t.elapsed().as_secs_f64() > TOLD);
        self.untold && self.doubt.is_empty() && !self.checking && (long || idle)
    }
}

/// A picture that was asked for.
struct Got {
    mark: u64,
    /// None: it was given up.
    drawn: Option<Drawn>,
    sharp: bool,
    /// Something in it is only close to what it should be.
    close: bool,
    /// A file itself had to be read for it.
    own: bool,
    /// Seconds. None: it was kept.
    took: Option<f64>,
    /// Who drew it, and how long that took without the files.
    drew: Option<(Who, f64)>,
}

/// One picture, kept or new. `along`: others follow, one after the other.
fn get(
    all: &All,
    cut: &Cut,
    (hand, card): (&mut Hand, bool),
    (f, size, want): (i64, [u32; 2], Want),
    along: bool,
    stop: &(dyn Fn() -> bool + Sync),
) -> Got {
    let mark = cut.mark(f);
    let kept = |sharp| all.kept().get(&(mark, size, sharp));
    let got =
        |drawn, sharp| Got { mark, drawn, sharp, close: false, own: false, took: None, drew: None };
    // In between others a single sharp one would only be a flash.
    if !along && let Some(d) = kept(true) {
        return got(Some(d), true);
    }
    if want != Want::Sharp
        && let Some(d) = kept(false).filter(|d| want != Want::Fine || !d.better)
    {
        return got(Some(d), false);
    }
    let begun = Instant::now();
    let seen = cut.eye.seen(cut.comp.as_deref(), f as f64, &*cut.stock);
    let needs = cut.needs(&seen, size);
    let better = !cut.fine(&needs).is_empty();
    let want = if want == Want::Fine && !better { Want::Right } else { want };
    // All of them side by side: then there is little left to wait for. Which
    // one is close to the right one only the one who draws has to know.
    let read = AtomicBool::new(false);
    if needs.len() > 1 && want != Want::Close {
        team::each(needs.into_iter(), |(source, at, need)| {
            let mut view = cut.stock.view(cut.rate, want, along, stop);
            view.early(&source, at, need);
            read.fetch_or(view.own, Ordering::Relaxed);
        });
    }
    let files = begun.elapsed().as_secs_f64();
    let mut view = cut.stock.view(cut.rate, want, along, stop);
    let (what, cards) = ((&**cut.eye.video(), &seen, size), card.then_some(&all.cards));
    let (sheet, who) = hand.draw(cards, &cut.stock, what, &mut view);
    let sheet = Arc::new(sheet);
    let took = begun.elapsed().as_secs_f64();
    let drew = Some((who, took - files - view.spent));
    let (small, close, sharp) = (view.small, view.close, want == Want::Sharp);
    if view.gone {
        return got(None, sharp);
    }
    let own = view.own || read.into_inner();
    let drawn = Drawn { sheet, small, better: small && better };
    if !close {
        all.kept().put((mark, size, sharp), drawn.clone(), drawn.sheet.bgra.len());
    }
    Got { mark, drawn: Some(drawn), sharp, close, own, took: Some(took), drew }
}

impl All {
    fn kept(&self) -> MutexGuard<'_, Kept<Key, Drawn>> {
        lock(&self.kept)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Does whatever is needed next.
fn draw(all: &All) {
    let _team = Team::new(helpers());
    let mut hand = Hand::default();
    let mut s = all.lock();
    while !s.quit {
        if s.draw.news(false) {
            s = told(all, s);
            continue;
        }
        let now = s.now(all);
        let work = match s.work(all, now) {
            Ok(w) => w,
            Err(long) => {
                let idle = s.run.is_none() && s.draw.news(true);
                s = if idle { told(all, s) } else { all.wait(s, long) };
                continue;
            }
        };
        let Some(cut) = s.draw.cut.clone() else { continue };
        let (turn, order) = (s.turn, s.order);
        let card = all.cards.get().is_some() && s.draw.ways.card();
        drop(s);
        let stop = || all.sound.turn.load(Ordering::Acquire) != turn;
        s = match work {
            Work::Check(some, size) => {
                let ready = |f: &i64| {
                    let mark = cut.mark(*f);
                    all.kept().has(&(mark, size, false)).then_some((*f, mark))
                };
                let some = some.iter().filter(|f| **f < cut.count).filter_map(ready);
                let some: Vec<_> = some.collect();
                let mut s = all.lock();
                if s.is_cut(&cut) && s.draw.known.0 == size {
                    s.draw.line.extend(some);
                    s.draw.checking = false;
                }
                s
            }
            Work::Keep(f, size, want) => {
                let got = get(all, &cut, (&mut hand, card), (f, size, want), true, &stop);
                let mut s = all.lock();
                s.note(&cut, f, size, &got, false);
                s
            }
            Work::Show(w) => {
                let ask = (w.f, w.size, w.want);
                let got = get(all, &cut, (&mut hand, card), ask, w.plays, &stop);
                let mut s = all.lock();
                if w.plays && s.order == order {
                    s.draw.making = s.draw.making.saturating_sub(1);
                }
                s.note(&cut, w.f, w.size, &got, w.plays);
                s.show(&cut, (turn, order), &w, got);
                all.bell.notify_all();
                s
            }
        };
    }
}

impl State {
    /// How long it took, and that it is ready.
    fn note(&mut self, cut: &Arc<Cut>, f: i64, size: [u32; 2], got: &Got, plays: bool) {
        if !self.is_cut(cut) {
            return;
        }
        let full = self.draw.known.0;
        // To find a place in a file takes far longer than to read on in it.
        let counts = !got.sharp && !got.close && (plays || !got.own);
        match got.took.filter(|_| counts) {
            Some(t) if size == full => self.draw.took(t),
            Some(t) => self.draw.took(t * self.draw.ways.smaller()),
            None => {}
        }
        if let Some((who, t)) = got.drew.filter(|(who, _)| size == full || *who == Who::Late) {
            self.draw.ways.took(who, t);
        }
        if size == full && !got.sharp && !got.close && got.drawn.is_some() {
            self.draw.there(f, got.mark);
        }
    }

    /// Puts it where the one who shows them looks, unless nobody needs it any
    /// more.
    fn show(&mut self, cut: &Arc<Cut>, (turn, order): (u64, u64), w: &Wanted, got: Got) {
        let Some(drawn) = got.drawn else { return };
        // While it is dragged, or changes all the time, a picture that comes
        // too late is still better than none.
        let same = |c: &Arc<Cut>| Arc::ptr_eq(&c.stock, &cut.stock) && c.comp == cut.comp;
        let fresh = self.turn == turn || (w.drag && self.drag);
        if !fresh || !self.draw.cut.as_ref().is_some_and(same) {
            return;
        }
        if !w.plays && self.order == order {
            self.draw.small |= drawn.small && !got.sharp;
            self.draw.sharp |= got.sharp;
        }
        let whole = w.size == self.draw.known.0 && !got.close;
        let rank = if got.sharp {
            Rank::Film
        } else if whole {
            Rank::Copy
        } else {
            Rank::Rough
        };
        self.ready.push(Made {
            order,
            from: w.span[0],
            to: w.span[1],
            film: cut.time(w.f as usize),
            number: Some(w.f as u32),
            mark: got.mark,
            rank,
            took: got.took.unwrap_or(0.0) as f32,
            image: Image::Sheet(drawn.sheet),
        });
    }
}

/// Says which pictures are ready.
fn told<'a>(all: &'a All, mut s: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
    let (size, film) = (s.draw.known.0, s.number());
    let kept = all.kept();
    s.draw.line.retain(|_, mark| kept.has(&(*mark, size, false)));
    drop(kept);
    let mut parts: Vec<[i64; 2]> = Vec::new();
    for f in s.draw.line.keys() {
        match parts.last_mut() {
            Some(p) if p[1] == *f => p[1] += 1,
            _ => parts.push([*f, *f + 1]),
        }
    }
    (s.draw.untold, s.draw.told) = (false, Some(Instant::now()));
    drop(s);
    all.tell(film, Say::Kept { parts });
    all.lock()
}

#[cfg(test)]
mod tests;
