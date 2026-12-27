//! Pictures one behind the other in one file, each by itself, and when each
//! is shown. Editing copies and thumbnails are kept like this.
//!
//! ```text
//! mark                                                     8 bytes
//! the pictures: JPEG, and a grey one when parts can be seen through
//! for each: its time, its place, the lengths of both      24 bytes
//! size, matrix, range, how many, end, mark                36 bytes
//! ```
//! All numbers are little-endian. Without its end the file does not open.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::jpeg;
use crate::picture::{Colours, Matrix, Planes, half};

const MARK: &[u8; 8] = b"BHFILM01";
const EACH: usize = 24;
const TAIL: usize = 36;

struct Place {
    at: i64,
    from: u64,
    long: [u32; 2],
}

/// One picture, written.
#[derive(Default)]
pub struct Packed {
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
        Ok(Self { out, part, to: to.to_path_buf() })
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
    pub fn new(to: &Path, size: [u32; 2]) -> io::Result<Self> {
        let mut out = Whole::new(to)?;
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
        let long = [&p.colour, &p.clear].map(|b| b.len() as u32);
        self.out.write(&p.colour)?;
        self.out.write(&p.clear)?;
        self.all.push(Place { at, from: self.from, long });
        self.from += u64::from(long[0]) + u64::from(long[1]);
        Ok(())
    }

    pub fn finish(mut self, end: i64) -> io::Result<()> {
        for p in &self.all {
            self.out.write(&p.at.to_le_bytes())?;
            self.out.write(&p.from.to_le_bytes())?;
            self.out.write(&p.long[0].to_le_bytes())?;
            self.out.write(&p.long[1].to_le_bytes())?;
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

/// An editing copy, open. Many can read from it at the same time.
pub struct Strip {
    file: File,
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
                Place { at: long(0) as i64, from: long(8), long: [short(16), short(20)] }
            })
            .collect();
        let inside =
            |p: &Place| p.from.saturating_add(u64::from(p.long[0]) + u64::from(p.long[1])) <= list;
        if !all.iter().all(inside) || !all.is_sorted_by_key(|p| p.at) {
            return Err(bad());
        }
        let matrix = match n(8) & 0xff {
            0 => Matrix::Bt601,
            1 => Matrix::Bt709,
            _ => Matrix::Bt2020,
        };
        Ok(Self {
            file,
            size: [n(0), n(4)],
            colours: Colours { matrix, full: n(8) >> 8 & 1 == 1 },
            end: i64::from_le_bytes(std::array::from_fn(|k| tail[20 + k])),
            all,
        })
    }

    /// Nothing shines through any of its pictures.
    pub fn is_solid(&self) -> bool {
        self.all.iter().all(|p| p.long[1] == 0)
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

    /// None when the file is damaged there.
    pub fn picture(&self, i: usize) -> Option<Planes> {
        let p = self.all.get(i)?;
        let mut b = vec![0; p.long[0] as usize + p.long[1] as usize];
        read_at(&self.file, &mut b, p.from).ok()?;
        let (colour, clear) = b.split_at(p.long[0] as usize);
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
