//! A model's files read into the PC's memory while it loads. The runtime
//! only maps them: without this it reads tens of gigabytes from the disk
//! during the first answer, which then takes minutes (33 tokens a second
//! read at first against 160 and more, 2026-12-28).

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Parts bigger than this are tables of which an answer needs a few rows:
/// they stay on the disk.
const TABLE: u64 = 2 << 30;
/// Read at once.
const PIECE: u64 = 16 << 20;
const READERS: usize = 4;
/// Memory left for everything else.
const LEAVE: u64 = 3 << 30;

/// A stretch of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    file: usize,
    at: u64,
    len: u64,
}

/// Reads the model's parts, as far as `free` bytes of memory allow, until
/// `go_on` says no. Returns how many bytes were read.
pub fn warm(model: &Path, free: u64, go_on: impl Fn() -> bool + Sync) -> u64 {
    let files = parts(model);
    let mut left = free.saturating_sub(LEAVE);
    let mut pieces = Vec::new();
    for (file, path) in files.iter().enumerate() {
        for (at, len) in stretches(path).unwrap_or_default() {
            let end = at + len.min(left);
            left -= len.min(left);
            let mut at = at;
            while at < end {
                let len = PIECE.min(end - at);
                pieces.push(Piece { file, at, len });
                at += len;
            }
        }
    }
    let (next, read) = (AtomicUsize::new(0), AtomicU64::new(0));
    std::thread::scope(|scope| {
        for _ in 0..READERS {
            scope.spawn(|| {
                let mut open: Vec<Option<File>> =
                    files.iter().map(|path| File::open(path).ok()).collect();
                let mut buffer = vec![0; PIECE as usize];
                while let Some(piece) = pieces.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if !go_on() {
                        return;
                    }
                    let Some(file) = open[piece.file].as_mut() else { continue };
                    let buffer = &mut buffer[..piece.len as usize];
                    if file.seek(SeekFrom::Start(piece.at)).is_ok()
                        && file.read_exact(buffer).is_ok()
                    {
                        read.fetch_add(piece.len, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    read.into_inner()
}

/// How big all its files are together.
pub fn size(model: &Path) -> u64 {
    parts(model).iter().filter_map(|path| path.metadata().ok()).map(|m| m.len()).sum()
}

/// All files of the model: big ones come in parts.
fn parts(model: &Path) -> Vec<PathBuf> {
    let name = model.to_string_lossy();
    let count = name
        .split_once("-00001-of-")
        .and_then(|(_, tail)| tail.strip_suffix(".gguf")?.parse::<u32>().ok());
    match count {
        Some(count) => (1..=count)
            .map(|n| PathBuf::from(name.replace("-00001-of-", &format!("-{n:05}-of-"))))
            .collect(),
        None => vec![model.to_path_buf()],
    }
}

/// Where the parts of the model are in a file, without the big tables; what
/// lies side by side is one stretch. `None`: not a file of this kind.
fn stretches(path: &Path) -> Option<Vec<(u64, u64)>> {
    let mut file = BufReader::with_capacity(1 << 20, File::open(path).ok()?);
    let size = file.get_ref().metadata().ok()?.len();
    let mut offsets = offsets(&mut file)?;
    // The parts begin at the next multiple of 32.
    let start = file.stream_position().ok()?.next_multiple_of(32);
    offsets.sort_unstable();
    offsets.push(size.checked_sub(start)?);
    let mut out: Vec<(u64, u64)> = Vec::new();
    for pair in offsets.windows(2) {
        let (at, len) = (start + pair[0], pair[1].checked_sub(pair[0])?);
        if len > TABLE {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.0 + last.1 == at => last.1 += len,
            _ => out.push((at, len)),
        }
    }
    Some(out)
}

/// The places of the parts, from the start of a GGUF file.
fn offsets(file: &mut (impl Read + Seek)) -> Option<Vec<u64>> {
    let mut magic = [0; 4];
    file.read_exact(&mut magic).ok()?;
    if &magic != b"GGUF" {
        return None;
    }
    let _version = u32_of(file)?;
    let (tensors, facts) = (u64_of(file)?, u64_of(file)?);
    for _ in 0..facts {
        skip_text(file)?;
        let kind = u32_of(file)?;
        skip_value(file, kind)?;
    }
    (0..tensors)
        .map(|_| {
            skip_text(file)?;
            let dimensions = u32_of(file)?;
            // The sizes, then the kind of number.
            file.seek_relative(i64::from(dimensions) * 8 + 4).ok()?;
            u64_of(file)
        })
        .collect()
}

fn skip_value(file: &mut (impl Read + Seek), kind: u32) -> Option<()> {
    let size = |kind: u32| match kind {
        0 | 1 | 7 => Some(1),
        2 | 3 => Some(2),
        4..=6 => Some(4),
        10..=12 => Some(8),
        _ => None,
    };
    match kind {
        8 => skip_text(file),
        9 => {
            let (kind, count) = (u32_of(file)?, u64_of(file)?);
            if kind == 8 {
                (0..count).try_for_each(|_| skip_text(file))
            } else {
                file.seek_relative(i64::try_from(count.checked_mul(size(kind)?)?).ok()?).ok()
            }
        }
        _ => file.seek_relative(size(kind)? as i64).ok(),
    }
}

fn skip_text(file: &mut (impl Read + Seek)) -> Option<()> {
    let length = i64::try_from(u64_of(file)?).ok()?;
    file.seek_relative(length).ok()
}

fn u32_of(file: &mut impl Read) -> Option<u32> {
    let mut bytes = [0; 4];
    file.read_exact(&mut bytes).ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn u64_of(file: &mut impl Read) -> Option<u64> {
    let mut bytes = [0; 8];
    file.read_exact(&mut bytes).ok()?;
    Some(u64::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(out: &mut Vec<u8>, text: &str) {
        out.extend((text.len() as u64).to_le_bytes());
        out.extend(text.as_bytes());
    }

    #[test]
    fn a_models_parts_are_found_and_read() {
        let mut file = b"GGUF".to_vec();
        file.extend(3u32.to_le_bytes());
        file.extend(2u64.to_le_bytes());
        file.extend(3u64.to_le_bytes());
        text(&mut file, "general.architecture");
        file.extend(8u32.to_le_bytes());
        text(&mut file, "qwen");
        text(&mut file, "words");
        file.extend([9u32.to_le_bytes(), 8u32.to_le_bytes()].concat());
        file.extend(2u64.to_le_bytes());
        text(&mut file, "a");
        text(&mut file, "bc");
        text(&mut file, "layers");
        file.extend([4u32.to_le_bytes(), 40u32.to_le_bytes()].concat());
        for (name, at) in [("one", 64u64), ("two", 0)] {
            text(&mut file, name);
            file.extend(1u32.to_le_bytes());
            file.extend(16u64.to_le_bytes());
            file.extend(0u32.to_le_bytes());
            file.extend(at.to_le_bytes());
        }
        let start = file.len().next_multiple_of(32);
        file.resize(start + 100, 7);
        let path = std::env::temp_dir().join(format!("bhippi-warm-{}.gguf", std::process::id()));
        std::fs::write(&path, &file).unwrap();
        assert_eq!(stretches(&path), Some(vec![(start as u64, 100)]));
        assert_eq!(warm(&path, u64::MAX, || true), 100);
        assert_eq!(warm(&path, LEAVE + 60, || true), 60, "no more than fits");
        assert_eq!(warm(&path, u64::MAX, || false), 0, "stopped");
        std::fs::write(&path, "something else").unwrap();
        assert_eq!(stretches(&path), None);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_big_model_comes_in_parts() {
        let names = parts(Path::new("m-00001-of-00003.gguf"));
        assert_eq!(names.last().unwrap(), Path::new("m-00003-of-00003.gguf"));
        assert_eq!((names.len(), parts(Path::new("m.gguf")).len()), (3, 1));
    }
}
