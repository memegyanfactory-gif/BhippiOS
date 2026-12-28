//! The sound of a film as samples in a file, so that any moment can be played
//! at once, and its wave as small numbers for painting.
//!
//! The samples are packed in blocks ([`squeeze`]), each by itself. How long
//! each of them is stands behind the last one.

use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use super::squeeze::{self, BLOCK};
use super::strip::{Whole, read_at};
use crate::sound::Stereo;

const SOUND: &[u8; 8] = b"BHTAPE02";
const WAVE: &[u8; 8] = b"BHWAVE01";
/// Mark, how many samples there are, how many sides.
const HEAD: usize = 24;
/// So many blocks stay ready: who plays needs each of them several times.
const READY: usize = 4;
/// Samples for one piece of the wave: 188 pieces a second.
const PIECE: usize = 256;
/// Each level of the wave puts so many pieces of the one below together.
const LEVEL: usize = 4;

fn head(mark: &[u8; 8], samples: u64, sides: u64) -> [u8; HEAD] {
    let all = [u64::from_le_bytes(*mark), samples, sides];
    std::array::from_fn(|i| all[i / 8].to_le_bytes()[i % 8])
}

/// The two numbers behind the mark.
fn read_head(file: &File, mark: &[u8; 8]) -> io::Result<[u64; 2]> {
    let mut b = [0; HEAD];
    read_at(file, &mut b, 0)?;
    let n = |i: usize| u64::from_le_bytes(std::array::from_fn(|k| b[i + k]));
    if &b[..8] != mark {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok([n(8), n(16)])
}

pub struct TapeWriter {
    /// None: only the wave is wanted.
    sound: Option<Whole>,
    wave: Whole,
    samples: u64,
    /// One when the source has only one: half the room on the disk.
    sides: usize,
    piece: Piece,
    /// Not enough for a block yet.
    rest: Vec<Stereo>,
    /// How long the blocks are.
    long: Vec<u32>,
}

#[derive(Default)]
struct Piece {
    count: usize,
    low: f32,
    high: f32,
    sum: f64,
}

impl Piece {
    fn add(&mut self, s: &Stereo) {
        self.low = self.low.min(s[0]).min(s[1]);
        self.high = self.high.max(s[0]).max(s[1]);
        self.sum += f64::from(s[0] * s[0] + s[1] * s[1]) / 2.0;
        self.count += 1;
    }

    /// Lowest, highest, and how loud it is on the whole.
    fn take(&mut self) -> [i16; 3] {
        let loud = (self.sum / self.count.max(1) as f64).sqrt() as f32;
        let all = [self.low, self.high, loud].map(|v| (v * 32767.0).round() as i16);
        *self = Self::default();
        all
    }
}

impl TapeWriter {
    pub fn new(sound: Option<&Path>, wave: &Path) -> io::Result<Self> {
        let (mut sound, mut wave) = (sound.map(Whole::sure).transpose()?, Whole::sure(wave)?);
        sound.iter_mut().try_for_each(|s| s.write(&[0; HEAD]))?;
        wave.write(&[0; HEAD])?;
        let (piece, rest, long) = (Piece::default(), Vec::new(), Vec::new());
        Ok(Self { sound, wave, samples: 0, sides: 0, piece, rest, long })
    }

    /// `channels` are those of the source: the first time counts.
    pub fn push(&mut self, s: &[Stereo], channels: usize) -> io::Result<()> {
        if self.sides == 0 {
            self.sides = channels.clamp(1, 2);
        }
        self.samples += s.len() as u64;
        for s in s {
            self.piece.add(s);
            if self.piece.count == PIECE {
                self.end_piece()?;
            }
        }
        if self.sound.is_none() {
            return Ok(());
        }
        self.rest.extend_from_slice(s);
        let rest = std::mem::take(&mut self.rest);
        let (blocks, left) = rest.as_chunks::<BLOCK>();
        blocks.iter().try_for_each(|b| self.block(b))?;
        self.rest.extend_from_slice(left);
        Ok(())
    }

    fn block(&mut self, s: &[Stereo]) -> io::Result<()> {
        let mut out = Vec::new();
        squeeze::pack(s, self.sides, &mut out);
        self.long.push(out.len() as u32);
        self.sound.as_mut().map_or(Ok(()), |to| to.write(&out))
    }

    fn end_piece(&mut self) -> io::Result<()> {
        self.piece.take().iter().try_for_each(|v| self.wave.write(&v.to_le_bytes()))
    }

    /// Gives back how many samples there are.
    pub fn finish(mut self) -> io::Result<u64> {
        if self.piece.count > 0 {
            self.end_piece()?;
        }
        let rest = std::mem::take(&mut self.rest);
        if !rest.is_empty() {
            self.block(&rest)?;
        }
        if let Some(sound) = &mut self.sound {
            self.long.iter().try_for_each(|n| sound.write(&n.to_le_bytes()))?;
        }
        let head = |mark| head(mark, self.samples, self.sides.max(1) as u64);
        let (sound, wave) = (head(SOUND), head(WAVE));
        self.wave.finish(Some(&wave))?;
        self.sound.map_or(Ok(()), |s| s.finish(Some(&sound)))?;
        Ok(self.samples)
    }
}

/// The samples of a source, open. Many can read from it at the same time.
pub struct Tape {
    file: File,
    /// How many there are, 48,000 a second.
    pub samples: u64,
    sides: usize,
    /// Where each block begins, and where the last one ends.
    places: Vec<u64>,
    /// The blocks that were needed last, the newest first.
    ready: Mutex<Vec<(usize, Arc<[Stereo]>)>>,
}

impl Tape {
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let [samples, sides] = read_head(&file, SOUND)?;
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        let (end, count) = (file.metadata()?.len(), samples.div_ceil(BLOCK as u64));
        let list = count.checked_mul(4).and_then(|n| end.checked_sub(n)).ok_or_else(bad)?;
        let mut b = vec![0; (end - list) as usize];
        read_at(&file, &mut b, list)?;
        let mut places = vec![HEAD as u64];
        let mut at = HEAD as u64;
        for long in b.as_chunks::<4>().0 {
            at += u64::from(u32::from_le_bytes(*long));
            places.push(at);
        }
        if at != list {
            return Err(bad());
        }
        let ready = Mutex::new(Vec::new());
        Ok(Self { file, samples, sides: sides.clamp(1, 2) as usize, places, ready })
    }

    /// All samples of a block. None where the file is damaged.
    fn block(&self, i: usize) -> Option<Arc<[Stereo]>> {
        let locked = || self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let mut ready = locked();
            if let Some(k) = ready.iter().position(|r| r.0 == i) {
                ready[..=k].rotate_right(1);
                return Some(ready[0].1.clone());
            }
        }
        let (from, to) = (*self.places.get(i)?, *self.places.get(i + 1)?);
        let mut b = Vec::with_capacity((to - from) as usize + 8);
        b.resize((to - from) as usize, 0);
        read_at(&self.file, &mut b, from).ok()?;
        let count = (self.samples as usize - i * BLOCK).min(BLOCK);
        let all: Arc<[Stereo]> = squeeze::unpack(&mut b, self.sides, count)?.into();
        let mut ready = locked();
        ready.truncate(READY - 1);
        ready.insert(0, (i, all.clone()));
        Some(all)
    }

    /// Fills `out` from this sample on. Before the beginning, after the end
    /// and where the disk fails it is quiet.
    pub fn read(&self, from: i64, out: &mut [Stereo]) {
        out.fill([0.0; 2]);
        let end = (from + out.len() as i64).min(self.samples as i64);
        let begin = from.max(0);
        if begin >= end {
            return;
        }
        let mut out = &mut out[(begin - from) as usize..(end - from) as usize];
        let mut at = begin as usize;
        while !out.is_empty() {
            let (i, first) = (at / BLOCK, at % BLOCK);
            let n = (BLOCK - first).min(out.len());
            let (some, rest) = out.split_at_mut(n);
            if let Some(all) = self.block(i) {
                some.copy_from_slice(&all[first..][..n]);
            }
            (out, at) = (rest, at + n);
        }
    }
}

/// The wave of a sound, for painting it at any zoom.
#[derive(Default)]
pub struct Waves {
    /// Lowest, highest, loudness: for every piece, then for every four of
    /// these, and so on.
    levels: Vec<Vec<[i16; 3]>>,
    pub samples: u64,
}

impl Waves {
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let [samples, _] = read_head(&file, WAVE)?;
        let room = file.metadata()?.len().saturating_sub(HEAD as u64) / 6;
        let mut b = vec![0; samples.div_ceil(PIECE as u64).min(room) as usize * 6];
        read_at(&file, &mut b, HEAD as u64)?;
        let two = |b: &[u8; 6]| [0, 2, 4].map(|i| i16::from_le_bytes([b[i], b[i + 1]]));
        let first = b.as_chunks::<6>().0.iter().map(two).collect();
        let mut levels: Vec<Vec<[i16; 3]>> = vec![first];
        while let Some(last) = levels.last().filter(|l| l.len() > LEVEL) {
            let next = last.chunks(LEVEL).map(together).collect();
            levels.push(next);
        }
        Ok(Self { levels, samples })
    }

    /// The lowest and the highest point between two samples and how loud it
    /// is there, each from -1 to 1. Quick, however far apart they are.
    pub fn between(&self, from: f64, to: f64) -> [f32; 3] {
        let (from, to) = (from.max(0.0), to.min(self.samples as f64));
        if to <= from {
            return [0.0; 3];
        }
        let (mut level, mut size) = (0, PIECE as f64);
        while level + 1 < self.levels.len() && (to - from) / (size * LEVEL as f64) >= 1.0 {
            (level, size) = (level + 1, size * LEVEL as f64);
        }
        let Some(all) = self.levels.get(level) else { return [0.0; 3] };
        let first = ((from / size) as usize).min(all.len().saturating_sub(1));
        let last = ((to / size).ceil() as usize).clamp(first + 1, all.len().max(first + 1));
        let some = all.get(first..last.min(all.len())).unwrap_or(&[]);
        together(some).map(|v| f32::from(v) / 32767.0)
    }
}

fn together(all: &[[i16; 3]]) -> [i16; 3] {
    let low = all.iter().map(|p| p[0]).min().unwrap_or(0);
    let high = all.iter().map(|p| p[1]).max().unwrap_or(0);
    let sum: f64 = all.iter().map(|p| f64::from(p[2]).powi(2)).sum();
    [low, high, (sum / all.len().max(1) as f64).sqrt() as i16]
}
