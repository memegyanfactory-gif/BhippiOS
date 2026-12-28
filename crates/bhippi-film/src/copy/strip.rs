//! Pictures one behind the other in one file and when each is shown. Editing
//! copies and thumbnails are kept like this.
//!
//! ```text
//! mark                                                     8 bytes
//! the pictures: a JPEG, and a grey one when parts can be seen through; or
//! how the parts of another one moved, and a JPEG of what is new
//! for each: its time, its place, which one it leans on (itself: none), the
//! lengths of the moves, the JPEG and the grey one         32 bytes
//! size, matrix, range, how many, end, mark                36 bytes
//! ```
//! All numbers are little-endian. Without its end the file does not open.
//! What a picture leans on stands by itself, so two readings are enough for
//! any of them.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use super::lean;
use crate::jpeg;
use crate::kept::Kept;
use crate::picture::{Colours, Matrix, Planes, half};

const MARK: &[u8; 8] = b"BHFILM02";
const EACH: usize = 32;
const TAIL: usize = 36;

struct Place {
    at: i64,
    from: u64,
    /// The one it leans on. Itself: it stands alone.
    on: u32,
    /// How long its moves, its JPEG and the grey one are.
    long: [u32; 3],
}

impl Place {
    fn all(&self) -> u64 {
        self.long.iter().map(|n| u64::from(*n)).sum()
    }
}

/// One picture, written.
#[derive(Default)]
pub struct Packed {
    /// How many further on the one lies on which it leans. 0: it stands alone.
    pub on: i32,
    /// How the parts of that one moved.
    pub moves: Vec<u8>,
    pub colour: Vec<u8>,
    /// How much of it is there. Empty: all of it.
    pub clear: Vec<u8>,
    pub colours: Option<Colours>,
}

/// Bytes from this place on, whoever else reads at the same time.
pub fn read_at(file: &File, mut out: &mut [u8], mut at: u64) -> io::Result<()> {
    while !out.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(file, out, at)?;
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(file, out, at)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        out = &mut out[n..];
        at += n as u64;
    }
    Ok(())
}

/// Written beside its place under another name, and put there when it is
/// complete. What is given up disappears.
pub struct Whole {
    out: Option<BufWriter<File>>,
    part: PathBuf,
    to: PathBuf,
    /// It is put there only when the disk has all of it.
    sure: bool,
}

impl Whole {
    pub fn new(to: &Path) -> io::Result<Self> {
        // The same may be made twice at once: by a look and by a copy.
        static TIMES: AtomicU64 = AtomicU64::new(0);
        let n = TIMES.fetch_add(1, Ordering::Relaxed);
        let mut part = to.as_os_str().to_owned();
        part.push(format!(".{}-{n}.part", std::process::id()));
        let part = PathBuf::from(part);
        let out = Some(BufWriter::with_capacity(1 << 20, File::create(&part)?));
        Ok(Self { out, part, to: to.to_path_buf(), sure: false })
    }

    /// The same for what is large, and long to make: when the power goes in
    /// the next moment, all of it is there or nothing.
    pub fn sure(to: &Path) -> io::Result<Self> {
        let mut one = Self::new(to)?;
        one.sure = true;
        Ok(one)
    }

    pub fn write(&mut self, b: &[u8]) -> io::Result<()> {
        self.out.as_mut().map_or(Ok(()), |o| o.write_all(b))
    }

    /// `head` goes over the beginning, for what is known only now.
    pub fn finish(mut self, head: Option<&[u8]>) -> io::Result<()> {
        use std::io::Seek;
        let Some(out) = self.out.take() else { return Ok(()) };
        let mut file = out.into_inner().map_err(|e| e.into_error())?;
        if let Some(head) = head {
            file.seek(io::SeekFrom::Start(0))?;
            file.write_all(head)?;
        }
        if self.sure {
            file.sync_all()?;
        }
        drop(file);
        put(&self.part, &self.to)
    }
}

/// Puts a finished file into its place. While another one does the same, or
/// looks at what was there before, Windows refuses: a little later it works.
fn put(part: &Path, to: &Path) -> io::Result<()> {
    let mut wait = 1;
    loop {
        let done = std::fs::rename(part, to);
        let Err(e) = &done else { return done };
        let refused = cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32));
        if !refused || wait > 256 {
            let _ = std::fs::remove_file(part);
            return done;
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
        wait *= 2;
    }
}

impl Drop for Whole {
    fn drop(&mut self) {
        if self.out.take().is_some() {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

pub struct StripWriter {
    out: Whole,
    size: [u32; 2],
    colours: Colours,
    all: Vec<Place>,
    from: u64,
}

impl StripWriter {
    pub fn new(to: Whole, size: [u32; 2]) -> io::Result<Self> {
        let mut out = to;
        out.write(MARK)?;
        let colours = Colours::usual(size[1]);
        Ok(Self { out, size, colours, all: Vec::new(), from: MARK.len() as u64 })
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn push(&mut self, at: i64, p: &Packed) -> io::Result<()> {
        if let Some(c) = p.colours.filter(|_| self.all.is_empty()) {
            self.colours = c;
        }
        let all = [&p.moves, &p.colour, &p.clear];
        all.iter().try_for_each(|b| self.out.write(b))?;
        let on = self.all.len() as i64 + i64::from(p.on);
        let place = Place { at, from: self.from, on: on as u32, long: all.map(|b| b.len() as u32) };
        self.from += place.all();
        self.all.push(place);
        Ok(())
    }

    pub fn finish(mut self, end: i64) -> io::Result<()> {
        for p in &self.all {
            self.out.write(&p.at.to_le_bytes())?;
            self.out.write(&p.from.to_le_bytes())?;
            for n in [p.on, p.long[0], p.long[1], p.long[2]] {
                self.out.write(&n.to_le_bytes())?;
            }
        }
        let matrix = match self.colours.matrix {
            Matrix::Bt601 => 0u32,
            Matrix::Bt709 => 1,
            Matrix::Bt2020 => 2,
        };
        let full = u32::from(self.colours.full);
        for n in [self.size[0], self.size[1], matrix | full << 8, self.all.len() as u32, 0] {
            self.out.write(&n.to_le_bytes())?;
        }
        self.out.write(&end.to_le_bytes())?;
        self.out.write(MARK)?;
        self.out.finish(None)
    }
}

/// The pictures that others lean on, as long as they are needed: whoever
/// plays goes through their neighbours one by one.
static LEANT_ON: OnceLock<Mutex<Kept<(u64, u32), Leant>>> = OnceLock::new();
/// So many bytes of them, for all open copies together.
const LEANT: usize = 32 << 20;

/// Read once, also when several need it at the same time.
type Leant = Arc<OnceLock<Option<Planes>>>;

/// An editing copy, open. Many can read from it at the same time.
pub struct Strip {
    file: File,
    /// Which of the open ones this is.
    number: u64,
    pub size: [u32; 2],
    pub colours: Colours,
    /// Where the last picture ends.
    pub end: i64,
    all: Vec<Place>,
}

impl Strip {
    pub fn open(path: &Path) -> io::Result<Self> {
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        let file = File::open(path)?;
        let long = file.metadata()?.len();
        let mut tail = [0; TAIL];
        let from = long.checked_sub(TAIL as u64).ok_or_else(bad)?;
        read_at(&file, &mut tail, from)?;
        let n = |i: usize| u32::from_le_bytes(std::array::from_fn(|k| tail[i + k]));
        let count = n(12) as usize;
        let list = from.checked_sub((count * EACH) as u64).ok_or_else(bad)?;
        if &tail[28..] != MARK || count == 0 || n(0) == 0 || n(4) == 0 {
            return Err(bad());
        }
        let mut b = vec![0; count * EACH];
        read_at(&file, &mut b, list)?;
        let all: Vec<Place> = b
            .as_chunks::<EACH>()
            .0
            .iter()
            .map(|b| {
                let long = |i: usize| u64::from_le_bytes(std::array::from_fn(|k| b[i + k]));
                let short = |i: usize| u32::from_le_bytes(std::array::from_fn(|k| b[i + k]));
                let place = [short(20), short(24), short(28)];
                Place { at: long(0) as i64, from: long(8), on: short(16), long: place }
            })
            .collect();
        let inside = |p: &Place| p.from.saturating_add(p.all()) <= list;
        // What a picture leans on is there and stands alone.
        let stands = |p: &Place| all.get(p.on as usize).is_some_and(|on| on.on == p.on);
        if !all.iter().all(|p| inside(p) && stands(p)) || !all.is_sorted_by_key(|p| p.at) {
            return Err(bad());
        }
        let matrix = match n(8) & 0xff {
            0 => Matrix::Bt601,
            1 => Matrix::Bt709,
            _ => Matrix::Bt2020,
        };
        static OPEN: AtomicU64 = AtomicU64::new(0);
        Ok(Self {
            file,
            number: OPEN.fetch_add(1, Ordering::Relaxed),
            size: [n(0), n(4)],
            colours: Colours { matrix, full: n(8) >> 8 & 1 == 1 },
            end: i64::from_le_bytes(std::array::from_fn(|k| tail[20 + k])),
            all,
        })
    }

    /// Nothing shines through any of its pictures.
    pub fn is_solid(&self) -> bool {
        self.all.iter().all(|p| p.long[2] == 0)
    }

    /// How many pictures there are: never none.
    pub fn count(&self) -> usize {
        self.all.len()
    }

    /// When this one is shown.
    pub fn time(&self, i: usize) -> i64 {
        self.all.get(i).map_or(self.end, |p| p.at)
    }

    /// Which one is shown at this time: before the first the first, after the
    /// end the last.
    pub fn shown(&self, at: i64) -> usize {
        self.all.partition_point(|p| p.at <= at).saturating_sub(1)
    }

    /// Whether it leans on no other one.
    #[cfg(test)]
    pub fn stands(&self, i: usize) -> bool {
        self.all[i].on as usize == i
    }

    /// None when the file is damaged there.
    pub fn picture(&self, i: usize) -> Option<Planes> {
        let p = self.all.get(i)?;
        let mut b = vec![0; p.all() as usize];
        read_at(&self.file, &mut b, p.from).ok()?;
        let (moves, b) = b.split_at(p.long[0] as usize);
        let (colour, clear) = b.split_at(p.long[1] as usize);
        if p.on as usize == i {
            return self.alone(colour, clear);
        }
        self.leant_on(p.on, |on| lean::back(moves, colour, on))?
    }

    /// Does something with a picture that others lean on.
    fn leant_on<T>(&self, i: u32, then: impl FnOnce(&Planes) -> T) -> Option<T> {
        let kept = LEANT_ON.get_or_init(|| Mutex::new(Kept::new(LEANT)));
        let locked = || kept.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (self.number, i);
        let one = {
            let mut kept = locked();
            kept.get(&key).unwrap_or_else(|| {
                let one = Leant::default();
                let [w, h] = self.size.map(|n| n as usize);
                kept.put(key, one.clone(), w * h * 3 / 2);
                one
            })
        };
        one.get_or_init(|| self.picture(i as usize)).as_ref().map(then)
    }

    fn alone(&self, colour: &[u8], clear: &[u8]) -> Option<Planes> {
        let (size, all) = jpeg::read(colour)?;
        let [y, u, v]: [Vec<u8>; 3] = all.try_into().ok()?;
        let [w, h] = half(self.size);
        if size != self.size || u.len() != (w * h) as usize || v.len() != u.len() {
            return None;
        }
        let a = match clear {
            [] => None,
            clear => {
                let (size, all) = jpeg::read(clear)?;
                Some(all.into_iter().next().filter(|_| size == self.size)?)
            }
        };
        Some(Planes { size, y, u, v, a, colours: self.colours })
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        if let Some(kept) = LEANT_ON.get() {
            let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
            kept.keep(|k| k.0 != self.number);
        }
    }
}
