//! The small pictures on clips. They are made away from the thread that
//! draws, a few at a time, what was asked for last first. Until one is there
//! the closest one of the same film stands in for it, so a clip that was
//! seen once never turns empty again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use bhippi_film::copy::Strip;
use bhippi_film::draw::{Grade, Painter, Pictures};
use bhippi_film::picture::Planes;
use bhippi_film::play::within;
use bhippi_film::ticks;
use bhippi_video::doc::Source;
use bhippi_video::seen::Eye;
use bhippi_video::{Id, Rate};
use gpui::RenderImage;

use crate::stage::drawable;

/// So many are kept; when there are more, those that were not seen for the
/// longest time go.
const MOST: usize = 900;
const FEWER: usize = 650;
/// So many are made in one go, and so many goes run side by side.
const GO: usize = 10;
const SIDE: usize = 3;
/// Heights are rounded up to this, so that a little more room does not mean
/// that all have to be made again.
const STEP: u32 = 16;

/// What a picture is of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Of {
    /// A film, and which copy of it: a better one may come later.
    Film(Id, u32),
    Comp(Id),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    of: Of,
    /// Its place among the pictures of the copy, or the moment of a comp.
    at: u32,
    /// Its colours, or what the comp looks like now.
    look: u64,
    high: u16,
}

/// How a picture is made.
#[derive(Clone)]
pub enum How {
    Film { strip: Arc<Strip>, grade: Grade },
    Comp { eye: Arc<Eye>, films: Arc<Films> },
}

/// The copies of all films, for comps.
pub type Films = HashMap<Id, Arc<Strip>>;

struct Thumb {
    /// None: it cannot be made.
    image: Option<Arc<RenderImage>>,
    seen: u64,
}

pub struct Job {
    key: Key,
    how: How,
    high: u32,
}

type Made = Vec<(Job, Option<Arc<RenderImage>>)>;

#[derive(Default)]
pub struct Thumbs {
    all: HashMap<Key, Thumb>,
    /// The newest picture of each moment, whatever its colours and size.
    near: HashMap<Of, BTreeMap<u32, Key>>,
    /// What the last painting would have liked to have.
    wishes: Vec<Job>,
    busy: HashSet<Key>,
    goes: usize,
    clock: u64,
}

impl Thumbs {
    /// A new painting begins: what the one before asked for and did not get
    /// is not needed unless it is asked for again.
    pub fn begin(&mut self) {
        self.clock += 1;
        self.wishes.clear();
    }

    /// The picture, or one that is close. `look` tells apart what looks
    /// different; `high` is how high it will be, in pixels.
    pub fn get(
        &mut self,
        of: &Of,
        at: u32,
        look: u64,
        high: f32,
        how: impl FnOnce() -> How,
    ) -> Option<Arc<RenderImage>> {
        let high = (high.max(1.0) as u32).div_ceil(STEP).max(2) * STEP;
        let key = Key { of: of.clone(), at, look, high: high as u16 };
        if let Some(t) = self.all.get_mut(&key) {
            t.seen = self.clock;
            if let Some(image) = &t.image {
                return Some(image.clone());
            }
        } else if !self.busy.contains(&key) {
            self.wishes.push(Job { key, how: how(), high });
        }
        self.close(of, at)
    }

    /// The closest one there is. Nothing is made for it.
    pub fn close(&mut self, of: &Of, at: u32) -> Option<Arc<RenderImage>> {
        let near = self.near.get(of)?;
        let before = near.range(..=at).next_back();
        let after = near.range(at..).next();
        let key = match (before, after) {
            (Some(a), Some(b)) => {
                if at - a.0 <= b.0 - at {
                    a.1
                } else {
                    b.1
                }
            }
            (a, b) => a.or(b)?.1,
        };
        let t = self.all.get_mut(key)?;
        t.seen = self.clock;
        t.image.clone()
    }

    /// What is to be made next. None: enough is under way, or nothing left.
    pub fn take(&mut self) -> Option<Vec<Job>> {
        if self.goes >= SIDE || self.wishes.is_empty() {
            return None;
        }
        // What was asked for last is at the right, and seen as well: all of
        // them were asked for by the same painting.
        let from = self.wishes.len().saturating_sub(GO);
        let jobs: Vec<Job> = self.wishes.drain(from..).collect();
        self.busy.extend(jobs.iter().map(|j| j.key.clone()));
        self.goes += 1;
        Some(jobs)
    }

    pub fn is_busy(&self) -> bool {
        self.goes > 0
    }

    /// Takes what was made. True: there is something new to see.
    pub fn put(&mut self, made: Made) -> bool {
        self.goes = self.goes.saturating_sub(1);
        let mut new = false;
        for (job, image) in made {
            self.busy.remove(&job.key);
            if image.is_some() {
                new = true;
                let near = self.near.entry(job.key.of.clone()).or_default();
                near.insert(job.key.at, job.key.clone());
            }
            self.all.insert(job.key, Thumb { image, seen: self.clock });
        }
        new
    }

    /// Lets go what was not seen for long. These have to leave the graphics
    /// card, too.
    pub fn old(&mut self) -> Vec<Arc<RenderImage>> {
        if self.all.len() <= MOST {
            return Vec::new();
        }
        let mut ages: Vec<u64> = self.all.values().map(|t| t.seen).collect();
        ages.sort_unstable();
        // What is seen right now stays, however much it is.
        let from = ages[ages.len() - FEWER].min(self.clock);
        self.drop_where(|_, t| t.seen < from)
    }

    /// Lets go of films that are not there any more, and of older copies.
    pub fn keep(&mut self, there: impl Fn(&Of) -> bool) -> Vec<Arc<RenderImage>> {
        self.drop_where(|k, _| !there(&k.of))
    }

    pub fn all(&mut self) -> Vec<Arc<RenderImage>> {
        self.drop_where(|_, _| true)
    }

    fn drop_where(&mut self, gone: impl Fn(&Key, &Thumb) -> bool) -> Vec<Arc<RenderImage>> {
        let mut out = Vec::new();
        self.all.retain(|k, t| {
            let go = gone(k, t);
            if go {
                out.extend(t.image.take());
            }
            !go
        });
        for near in self.near.values_mut() {
            near.retain(|_, k| self.all.contains_key(k));
        }
        self.near.retain(|_, near| !near.is_empty());
        out
    }

    pub fn count(&self) -> usize {
        self.all.len()
    }
}

/// Makes them. Not on the thread that draws.
pub fn make(jobs: Vec<Job>) -> Made {
    let mut painter = Painter::default();
    let one = |job: Job| {
        let image = match &job.how {
            How::Film { strip, grade } => film(strip, job.key.at as usize, job.high, grade),
            How::Comp { eye, films } => comp(&mut painter, eye, films, &job),
        };
        (job, image)
    };
    jobs.into_iter().map(one).collect()
}

fn film(strip: &Strip, i: usize, high: u32, grade: &Grade) -> Option<Arc<RenderImage>> {
    let mut small = strip.picture(i)?.small(within(strip.size, [high * 4, high]));
    if !grade.is_nothing() {
        grade.on(&mut small.bgra, small.clear, 1.0);
    }
    drawable(small.size, small.bgra)
}

fn comp(painter: &mut Painter, eye: &Eye, films: &Films, job: &Job) -> Option<Arc<RenderImage>> {
    let Of::Comp(id) = &job.key.of else { return None };
    let video = eye.video();
    // Wide enough for the widest tile.
    let size = within([video.size[0].max(1), video.size[1].max(1)], [job.high * 3, job.high]);
    let seen = eye.seen(Some(id), f64::from(job.key.at), &());
    let mut files = Small { films, rate: video.rate };
    let mut sheet = painter.draw(video, &seen, size, &mut files);
    drawable(sheet.size, std::mem::take(&mut sheet.bgra))
}

/// The pictures of the copies, for a comp that is only a few pixels high.
struct Small<'a> {
    films: &'a Films,
    rate: Rate,
}

impl Pictures for Small<'_> {
    fn picture(&mut self, s: &Arc<Source>, at: f64, _: [f64; 2]) -> Option<Arc<Planes>> {
        let strip = self.films.get(&s.id)?;
        strip.picture(strip.shown(ticks::begin(at as i64, self.rate))).map(Arc::new)
    }
}

/// Which pictures of a copy are taken when one tile covers so many of them:
/// every one, every second, every fourth … From close by there are those in
/// between; what was made before is used again.
pub fn coarse(i: usize, covers: f64) -> usize {
    let mut each = 1;
    while (each * 4) as f64 <= covers {
        each *= 2;
    }
    i / each * each
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(n: u8) -> Option<Arc<RenderImage>> {
        drawable([1, 1], vec![n, n, n, 255])
    }

    fn fake() -> How {
        let video = Arc::new(bhippi_video::Video::new("x", [4, 2], Rate::USUAL));
        How::Comp { eye: Arc::new(Eye::new(video)), films: Arc::default() }
    }

    fn film() -> Of {
        Of::Film("lake".into(), 0)
    }

    /// Makes everything that is asked for.
    fn all(t: &mut Thumbs) {
        while let Some(jobs) = t.take() {
            let made = jobs.into_iter().map(|j| {
                let n = j.key.at as u8;
                (j, image(n))
            });
            let made = made.collect();
            assert!(t.put(made));
        }
    }

    #[test]
    fn a_close_one_stands_in_until_the_right_one_is_there() {
        let mut t = Thumbs::default();
        t.begin();
        assert!(t.get(&film(), 4, 0, 60.0, fake).is_none());
        assert!(t.get(&film(), 4, 0, 60.0, fake).is_none(), "asked twice, made once");
        all(&mut t);
        t.begin();
        let four = t.get(&film(), 4, 0, 60.0, fake).unwrap();
        // Another moment, other colours, another height: the known one.
        for (at, look, high) in [(7, 0, 60.0), (4, 9, 60.0), (4, 0, 90.0)] {
            let near = t.get(&film(), at, look, high, fake).unwrap();
            assert!(Arc::ptr_eq(&near, &four));
        }
        all(&mut t);
        assert!(!Arc::ptr_eq(&t.get(&film(), 7, 0, 60.0, fake).unwrap(), &four));
        assert_eq!(t.count(), 4);
        // A little higher is the same picture.
        let [a, b] = [63.0, 50.0].map(|high| t.get(&film(), 7, 0, high, fake).unwrap());
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[test]
    fn a_few_at_a_time_and_only_what_is_still_seen() {
        let mut t = Thumbs::default();
        t.begin();
        (0..200).for_each(|i| assert!(t.get(&film(), i, 0, 60.0, fake).is_none()));
        let goes: Vec<_> = std::iter::from_fn(|| t.take()).collect();
        assert_eq!(goes.len(), SIDE);
        assert!(goes.iter().all(|g| g.len() == GO));
        // Meanwhile something else is looked at.
        t.begin();
        t.get(&film(), 500, 0, 60.0, fake);
        for g in goes {
            t.put(g.into_iter().map(|j| (j, image(1))).collect());
        }
        let last = t.take().unwrap();
        assert_eq!(last.len(), 1);
        assert_eq!(last[0].key.at, 500);
    }

    #[test]
    fn what_was_not_seen_for_long_goes() {
        let mut t = Thumbs::default();
        for i in 0..MOST as u32 + 100 {
            t.begin();
            t.get(&film(), i, 0, 60.0, fake);
            all(&mut t);
        }
        let old = t.old();
        assert!(old.len() >= 300, "{}", old.len());
        assert!(t.count() <= FEWER);
        assert!(t.old().is_empty());
        t.begin();
        assert!(t.get(&film(), MOST as u32 + 99, 0, 60.0, fake).is_some());
        // A film that is gone takes all of its pictures along.
        let all = t.count();
        assert_eq!(t.keep(|_| false).len(), all);
        assert!(t.get(&film(), MOST as u32 + 99, 0, 60.0, fake).is_none());
    }

    #[test]
    fn from_far_away_fewer_pictures_are_needed() {
        assert_eq!([0, 1, 5, 9].map(|i| coarse(i, 1.0)), [0, 1, 5, 9]);
        assert_eq!([0, 1, 5, 9].map(|i| coarse(i, 5.0)), [0, 0, 4, 8]);
        assert_eq!([0, 7, 17, 90].map(|i| coarse(i, 40.0)), [0, 0, 16, 80]);
        // Those of far away are among those of close by.
        for i in 0..500 {
            assert_eq!(coarse(coarse(i, 64.0), 9.0), coarse(i, 64.0));
        }
    }
}
