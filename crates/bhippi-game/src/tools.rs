//! Helper programs that ship inside Bhippi (engine plan G2.9). Self-updates
//! replace only `bhippi.exe`, so helpers are embedded in it and unpacked on
//! first use into `%LOCALAPPDATA%\BhippiOS\tools\<name>-<version>\`.
//!
//! Today: the TypeScript 7 checker (`tsc.exe` with its `lib/*.d.ts`,
//! Apache-2.0; its LICENSE and NOTICE are unpacked beside it).

use std::io::Read;
use std::path::{Path, PathBuf};

use bhippi_engine::world::EngineError;

const TS_FOLDER: &str = "typescript-7.0.2";

#[cfg(bhippi_ts_bundled)]
static TS_PACKAGE: Option<&[u8]> =
    Some(include_bytes!(concat!(env!("OUT_DIR"), "/typescript.tgz")));
#[cfg(not(bhippi_ts_bundled))]
static TS_PACKAGE: Option<&[u8]> = None;

/// Where unpacked tools live.
pub fn tools_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(base).join("BhippiOS").join("tools"))
}

/// Whether this build carries the TypeScript checker.
pub fn has_typescript() -> bool {
    TS_PACKAGE.is_some()
}

/// The checker, unpacked on first use. `None` when this build does not
/// carry it.
pub fn ensure_tsc() -> Result<Option<PathBuf>, EngineError> {
    let (Some(package), Some(dir)) = (TS_PACKAGE, tools_dir()) else { return Ok(None) };
    let dir = dir.join(TS_FOLDER);
    let tsc = dir.join("lib").join("tsc.exe");
    if tsc.is_file() && dir.join("lib").join("lib.es2022.d.ts").is_file() {
        return Ok(Some(tsc));
    }
    unpack_tgz(package, &dir, "package/")?;
    Ok(tsc.is_file().then_some(tsc))
}

/// Unpacks a gzip'd tar into `into`, keeping only entries under `prefix`
/// (which is removed). Paths with `..` are refused.
pub fn unpack_tgz(bytes: &[u8], into: &Path, prefix: &str) -> Result<usize, EngineError> {
    let fail = |m: String| EngineError::new("unpack_failed", into.display().to_string(), m);
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_end(&mut tar)
        .map_err(|e| fail(format!("bad gzip: {e}")))?;
    let tmp = into.with_extension("partial");
    let _ = std::fs::remove_dir_all(&tmp);
    let mut count = 0;
    let mut at = 0;
    while at + 512 <= tar.len() {
        let header = &tar[at..at + 512];
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let field = |range: std::ops::Range<usize>| {
            let raw = &header[range];
            let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
            String::from_utf8_lossy(&raw[..end]).trim().to_string()
        };
        let name = field(0..100);
        let ustar_prefix = field(345..500);
        let full = if ustar_prefix.is_empty() { name } else { format!("{ustar_prefix}/{name}") };
        let size = usize::from_str_radix(&field(124..136), 8)
            .map_err(|_| fail(format!("bad size for {full}")))?;
        let kind = header[156];
        at += 512;
        let data = tar.get(at..at + size).ok_or_else(|| fail(format!("{full} is cut off")))?;
        at += size.div_ceil(512) * 512;
        if !(kind == b'0' || kind == 0) {
            continue; // folders, links and extended headers
        }
        let Some(rel) = full.strip_prefix(prefix) else { continue };
        if rel.is_empty()
            || rel.split('/').any(|p| p == "..")
            || rel.starts_with('/')
            || rel.contains(':')
        {
            return Err(fail(format!("refused path {full}")));
        }
        let out = tmp.join(rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| fail(e.to_string()))?;
        }
        std::fs::write(&out, data).map_err(|e| fail(e.to_string()))?;
        count += 1;
    }
    let _ = std::fs::remove_dir_all(into);
    std::fs::rename(&tmp, into).map_err(|e| fail(e.to_string()))?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny tar.gz made here: one file under `package/`, one outside.
    fn sample() -> Vec<u8> {
        fn entry(tar: &mut Vec<u8>, name: &str, data: &[u8]) {
            let mut h = [0u8; 512];
            h[..name.len()].copy_from_slice(name.as_bytes());
            let size = format!("{:011o}\0", data.len());
            h[124..136].copy_from_slice(size.as_bytes());
            h[156] = b'0';
            tar.extend_from_slice(&h);
            tar.extend_from_slice(data);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        let mut tar = Vec::new();
        entry(&mut tar, "package/lib/tsc.txt", b"hello");
        entry(&mut tar, "other/skip.txt", b"no");
        tar.extend_from_slice(&[0u8; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &tar).unwrap();
        gz.finish().unwrap()
    }

    #[test]
    fn packages_unpack_under_their_prefix_only() {
        let dir = std::env::temp_dir().join(format!("bhippi-unpack-{}", std::process::id()));
        let n = unpack_tgz(&sample(), &dir, "package/").unwrap();
        assert_eq!(n, 1);
        assert_eq!(std::fs::read(dir.join("lib/tsc.txt")).unwrap(), b"hello");
        assert!(!dir.join("other").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    /// When this build carries the checker, it unpacks and runs.
    #[test]
    fn the_bundled_checker_unpacks_and_runs() {
        if !has_typescript() {
            eprintln!("TypeScript package not embedded in this build (cargo xtask tools): skipped");
            return;
        }
        let tsc = ensure_tsc().unwrap().expect("unpacked");
        let out = std::process::Command::new(&tsc).arg("--version").output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("7.0.2"));
    }
}
