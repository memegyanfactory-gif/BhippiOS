//! The setup exe is this crate's stub with a zip appended, then a 16-byte
//! trailer: the zip's length (u64, little endian) and the magic `BHIPKG01`.
//! The stub finds the zip from the end of its own file, so one stub build
//! serves every release.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"BHIPKG01";
pub const TRAILER_LEN: u64 = 16;

/// Where the appended zip sits in a file: `(offset, length)`.
pub fn find(file: &mut (impl Read + Seek)) -> io::Result<Option<(u64, u64)>> {
    let size = file.seek(SeekFrom::End(0))?;
    if size < TRAILER_LEN {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(size - TRAILER_LEN))?;
    let mut trailer = [0u8; 16];
    file.read_exact(&mut trailer)?;
    if &trailer[8..] != MAGIC {
        return Ok(None);
    }
    let len = u64::from_le_bytes(trailer[..8].try_into().unwrap_or_default());
    if len == 0 || len > size - TRAILER_LEN {
        return Ok(None);
    }
    Ok(Some((size - TRAILER_LEN - len, len)))
}

/// Writes `stub` + `zip` + trailer to `out`.
pub fn build(stub: &Path, zip: &Path, out: &Path) -> io::Result<()> {
    let mut output = File::create(out)?;
    io::copy(&mut File::open(stub)?, &mut output)?;
    let len = io::copy(&mut File::open(zip)?, &mut output)?;
    output.write_all(&len.to_le_bytes())?;
    output.write_all(MAGIC)?;
    output.flush()
}

/// A window onto part of a file, so the zip reader sees only the zip.
pub struct Slice<R> {
    inner: R,
    start: u64,
    len: u64,
    pos: u64,
}

impl<R: Read + Seek> Slice<R> {
    pub fn new(mut inner: R, start: u64, len: u64) -> io::Result<Self> {
        inner.seek(SeekFrom::Start(start))?;
        Ok(Self { inner, start, len, pos: 0 })
    }
}

impl<R: Read + Seek> Read for Slice<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.len.saturating_sub(self.pos);
        if left == 0 {
            return Ok(0);
        }
        let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..want])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for Slice<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::End(n) => i128::from(self.len) + i128::from(n),
            SeekFrom::Current(n) => i128::from(self.pos) + i128::from(n),
        };
        if target < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        let target = u64::try_from(target).unwrap_or(u64::MAX);
        self.inner.seek(SeekFrom::Start(self.start + target))?;
        self.pos = target;
        Ok(target)
    }
}

/// Opens the zip appended to `exe`, plus the stub's length (the bytes before it).
pub fn open(exe: &Path) -> io::Result<Option<(Slice<File>, u64)>> {
    let mut file = File::open(exe)?;
    match find(&mut file)? {
        Some((offset, len)) => Ok(Some((Slice::new(file, offset, len)?, offset))),
        None => Ok(None),
    }
}

/// The stub alone (the setup exe without its payload): copied into the
/// install folder as the uninstaller.
pub fn write_stub(exe: &Path, stub_len: Option<u64>, out: &Path) -> io::Result<()> {
    let mut input = File::open(exe)?;
    let mut output = File::create(out)?;
    match stub_len {
        Some(len) => io::copy(&mut (&mut input).take(len), &mut output)?,
        None => io::copy(&mut input, &mut output)?,
    };
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_round_trips_and_slices_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let (stub, zip, out) =
            (dir.path().join("stub.exe"), dir.path().join("p.zip"), dir.path().join("setup.exe"));
        std::fs::write(&stub, b"MZ stub bytes").unwrap();
        std::fs::write(&zip, b"PK zip bytes here").unwrap();
        build(&stub, &zip, &out).unwrap();

        let (mut slice, stub_len) = open(&out).unwrap().unwrap();
        assert_eq!(stub_len, 13);
        let mut read = Vec::new();
        slice.read_to_end(&mut read).unwrap();
        assert_eq!(read, b"PK zip bytes here");
        assert_eq!(slice.seek(SeekFrom::End(-5)).unwrap(), 12);
        let mut tail = String::new();
        slice.read_to_string(&mut tail).unwrap();
        assert_eq!(tail, " here");
        assert!(slice.seek(SeekFrom::Current(-100)).is_err());

        let un = dir.path().join("uninstall.exe");
        write_stub(&out, Some(stub_len), &un).unwrap();
        assert_eq!(std::fs::read(&un).unwrap(), b"MZ stub bytes");
        assert!(open(&un).unwrap().is_none(), "the uninstaller carries no payload");
    }

    #[test]
    fn files_without_a_trailer_have_no_payload() {
        let mut short = io::Cursor::new(b"tiny".to_vec());
        assert_eq!(find(&mut short).unwrap(), None);
        let mut bogus = io::Cursor::new(
            [vec![0u8; 20], 999u64.to_le_bytes().to_vec(), MAGIC.to_vec()].concat(),
        );
        assert_eq!(find(&mut bogus).unwrap(), None, "a length past the start is refused");
    }
}
