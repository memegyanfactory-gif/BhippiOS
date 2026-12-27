//! A film on its way: its pictures in pieces that are packed by themselves
//! and kept, and in the end one file, made of them without packing anything
//! again.

use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::Write;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::check::Fields;
use super::coder::{Packer, Way, Wish};
use super::known::Known;
use super::mp4::{One, Pictures, plan};
use super::nv12::Nv12;
use super::pieces::{Key, Pieces, sum};
use super::stop::{Stop, cannot, unwritten};
use super::stream::Sets;
use super::voice::Packets;
use crate::draw;

/// Counted up when pieces are written in another way.
const VERSION: u32 = 2;

/// What is known of a piece.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Head {
    sets: Sets,
    all: Vec<One>,
    /// Its first and its last picture, as they were drawn.
    pub ends: [Fields; 2],
    /// Of all that is packed in it.
    sum: u64,
}

/// The pictures of a film as one encoder makes them.
pub struct Film {
    pub way: Way,
    pub wish: Wish,
    pub pieces: Vec<Range<u32>>,
    keys: Vec<Key>,
    /// Of those that are there.
    pub heads: Vec<Option<Head>>,
}

impl Film {
    /// `seen`: a number for what is seen in each piece. Looks for those that
    /// are there.
    pub fn new(way: Way, wish: Wish, cut: &[(Range<u32>, Key)], all: &Pieces) -> Self {
        let how = (VERSION, draw::VERSION, &way, wish.size, wish.rate.parts(), wish.bits);
        let keys: Vec<Key> = cut.iter().map(|(_, seen)| Key::of(&("film", &how, seen))).collect();
        let heads = keys.iter().map(|k| all.about(*k)).collect();
        Self { way, wish, pieces: cut.iter().map(|c| c.0.clone()).collect(), keys, heads }
    }

    /// A clip that comes again is the same piece again: only the first one
    /// is made.
    fn missing(&self) -> Vec<usize> {
        let mut seen = HashSet::new();
        let new = |i: &usize| self.heads[*i].is_none() && seen.insert(self.keys[*i]);
        (0..self.heads.len()).filter(new).collect()
    }

    /// The same as numbers.
    pub fn makes(&self) -> Vec<Key> {
        self.missing().into_iter().map(|i| self.keys[i]).collect()
    }

    /// The pictures that have to be packed still.
    pub fn pictures(&self) -> Vec<u32> {
        self.missing().into_iter().flat_map(|i| self.pieces[i].clone()).collect()
    }

    /// Packs what is missing. `next` gives the pictures, one after the other.
    pub fn pack(
        &mut self,
        known: &Known,
        all: &Pieces,
        mut next: impl FnMut() -> Option<Arc<Nv12>>,
    ) -> Result<(), Stop> {
        let missing = self.missing();
        if missing.is_empty() {
            return Ok(());
        }
        let mut packer = Packer::new(&self.way, &self.wish).map_err(Stop::Refused)?;
        // Those that went in and did not come out yet.
        let mut inside: VecDeque<(usize, [Fields; 2])> = VecDeque::new();
        for i in missing {
            let mut first = None;
            let count = self.pieces[i].len();
            for n in 1..=count {
                let picture = next().ok_or(Stop::End)?;
                let fields = || Fields::of(&picture, self.wish.size);
                let begins = first.is_none().then_some(count);
                let first = first.get_or_insert_with(fields);
                if n == count {
                    inside.push_back((i, [first.clone(), fields()]));
                }
                packer.give(picture, begins).map_err(Stop::Refused)?;
                self.keep(&mut packer, &mut inside, known, all)?;
            }
        }
        packer.end().map_err(Stop::Refused)?;
        self.keep(&mut packer, &mut inside, known, all)
    }

    /// Writes down the pieces that are ready.
    fn keep(
        &mut self,
        packer: &mut Packer,
        inside: &mut VecDeque<(usize, [Fields; 2])>,
        known: &Known,
        all: &Pieces,
    ) -> Result<(), Stop> {
        for p in packer.take() {
            let Some((i, ends)) = inside.pop_front() else { continue };
            // Made of files that are others by now it would be a wrong one.
            known.same()?;
            let sum = sum(&p.data);
            let (key, head) = (self.keys[i], Head { sets: p.sets, all: p.all, ends, sum });
            all.put(key, &head, &p.data).map_err(|e| unwritten(&all.path(key), &e))?;
            for (_, to) in self.keys.iter().zip(&mut self.heads).filter(|(k, _)| **k == key) {
                *to = Some(head.clone());
            }
        }
        Ok(())
    }

    /// Everything there is to say about its stream, and every picture in the
    /// order in which they are packed.
    fn table(&self, all: &Pieces) -> Result<(Sets, Vec<One>), Stop> {
        let heads: Vec<&Head> = self.heads.iter().flatten().collect();
        // The newest says how it is: a new driver may say other things.
        let newest = heads.last().filter(|_| heads.len() == self.heads.len()).ok_or(Stop::Again)?;
        let others = self.keys.iter().zip(&heads).filter(|(_, h)| h.sets != newest.sets);
        let others: Vec<&Key> = others.map(|o| o.0).collect();
        if !others.is_empty() {
            others.iter().for_each(|k| all.remove(**k));
            return Err(Stop::Again);
        }
        let mut ones = Vec::with_capacity(heads.iter().map(|h| h.all.len()).sum());
        for h in &heads {
            let from = ones.len() as u32;
            ones.extend(h.all.iter().map(|o| One { shown: o.shown + from, ..*o }));
        }
        Ok((newest.sets.clone(), ones))
    }

    /// Its pieces are of no use.
    pub fn forget(&self, all: &Pieces) {
        self.keys.iter().for_each(|k| all.remove(*k));
        all.remove(self.stream());
    }

    /// A number for all of its pictures, just as they are packed.
    fn stream(&self) -> Key {
        let sums: Vec<_> = self.heads.iter().map(|h| h.as_ref().map(|h| h.sum)).collect();
        Key::of(&("right", &self.keys, sums))
    }

    /// These very pictures were in a finished film before, and right.
    pub fn was_right(&self, all: &Pieces) -> bool {
        all.about(self.stream()).unwrap_or(false)
    }

    pub fn is_right(&self, all: &Pieces) {
        // Without this the next one is looked at a little longer.
        let _ = all.put(self.stream(), &true, &[]);
    }

    /// Pictures to look at again in the finished file: the first, the last,
    /// and the first ones of so many pieces between them.
    pub fn some(&self, between: usize) -> Vec<(u32, Fields)> {
        let heads: Vec<(&Range<u32>, &Head)> = self
            .pieces
            .iter()
            .zip(&self.heads)
            .filter_map(|(p, h)| Some((p, h.as_ref()?)))
            .collect();
        let step = (heads.len() / (between + 1)).max(1);
        let begins = heads.iter().step_by(step).take(between + 1);
        let mut some: Vec<(u32, Fields)> =
            begins.map(|(p, h)| (p.start, h.ends[0].clone())).collect();
        if let Some((p, h)) =
            heads.last().filter(|(p, _)| p.end - 1 > some.last().map_or(0, |s| s.0))
        {
            some.push((p.end - 1, h.ends[1].clone()));
        }
        some
    }
}

/// A file that is written, but not yet safe on the disk.
pub struct Joined {
    pub bytes: u64,
    file: File,
}

impl Joined {
    /// Only then it may get its name: what is written last is lost first when
    /// the PC goes off.
    pub fn safe(&self, to: &Path) -> Result<(), Stop> {
        self.file.sync_all().map_err(|e| unwritten(to, &e).into())
    }
}

/// Puts pictures and sound into one file. `most`: if it had more bytes than
/// this, nothing is written.
pub fn join(
    film: Option<&Film>,
    sound: Option<&Packets>,
    most: Option<u64>,
    all: &Pieces,
    to: &Path,
) -> Result<Joined, Stop> {
    let ones = film.map(|f| f.table(all)).transpose()?;
    let pictures = film.zip(ones.as_ref()).map(|(f, (sets, ones))| Pictures {
        size: f.wish.size,
        rate: f.wish.rate,
        codec: f.way.codec,
        sets,
        all: ones,
    });
    let heard = sound.map(Packets::table);
    let odd = || cannot("The film cannot be put together", "its stream is an unusual one");
    let plan = plan(pictures.as_ref(), heard.as_ref()).ok_or_else(odd)?;
    if most.is_some_and(|m| plan.bytes > m) {
        return Err(Stop::Large(plan.bytes));
    }
    let sums = |f: &Film| f.heads.iter().flatten().map(|h| h.sum).collect::<Vec<_>>();
    let seen = film.map_or(Vec::new(), |f| f.keys.iter().copied().zip(sums(f)).collect());
    let mut parts =
        [Line::new(all, seen), Line::new(all, sound.map_or(Vec::new(), |s| s.keys.clone()))];
    let mut file = File::create(to).map_err(|e| unwritten(to, &e))?;
    file.write_all(&plan.head).map_err(|e| unwritten(to, &e))?;
    for run in plan.runs {
        let bytes: u64 = if run.sound {
            heard.iter().flat_map(|s| &s.all[run.all.clone()]).map(|n| u64::from(*n)).sum()
        } else {
            pictures.iter().flat_map(|p| &p.all[run.all.clone()]).map(|o| u64::from(o.bytes)).sum()
        };
        parts[usize::from(run.sound)].copy(bytes, &mut file, to)?;
    }
    Ok(Joined { bytes: plan.bytes, file })
}

/// Reads pieces as if they were one.
struct Line<'a> {
    all: &'a Pieces,
    /// Each with the sum it has to have.
    next: std::vec::IntoIter<(Key, u64)>,
    data: Vec<u8>,
    at: usize,
}

impl<'a> Line<'a> {
    fn new(all: &'a Pieces, keys: Vec<(Key, u64)>) -> Self {
        Self { all, next: keys.into_iter(), data: Vec::new(), at: 0 }
    }

    fn copy(&mut self, mut bytes: u64, to: &mut File, path: &Path) -> Result<(), Stop> {
        while bytes > 0 {
            if self.at == self.data.len() {
                // A damaged one is gone now, and made again.
                let next = self.next.next().and_then(|(k, sum)| self.all.data(k, sum));
                self.data = next.ok_or(Stop::Again)?;
                self.at = 0;
            }
            let n = bytes.min((self.data.len() - self.at) as u64) as usize;
            let some = &self.data[self.at..self.at + n];
            to.write_all(some).map_err(|e| unwritten(path, &e))?;
            (self.at, bytes) = (self.at + n, bytes - n as u64);
        }
        Ok(())
    }
}
