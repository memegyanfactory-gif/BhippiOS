//! The files that lie in the program, as `build.rs` packed them.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::OnceLock;

static ALL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/materials.bin"));

/// Every file by its name: `surfaces/rust.glsl`.
fn files() -> &'static BTreeMap<&'static str, &'static [u8]> {
    static FILES: OnceLock<BTreeMap<&str, &[u8]>> = OnceLock::new();
    FILES.get_or_init(|| {
        let (mut rest, mut out) = (ALL, BTreeMap::new());
        while let Some((&[a, b, size @ ..], after)) = rest.split_first_chunk::<6>() {
            let Some((name, after)) =
                after.split_at_checked(usize::from(u16::from_le_bytes([a, b])))
            else {
                break;
            };
            let Some((file, after)) = after.split_at_checked(u32::from_le_bytes(size) as usize)
            else {
                break;
            };
            if let Ok(name) = std::str::from_utf8(name) {
                out.insert(name, file);
            }
            rest = after;
        }
        out
    })
}

/// A picture as it is.
pub fn bytes(name: &str) -> Option<&'static [u8]> {
    files().get(name).copied()
}

pub fn text(name: &str) -> Option<String> {
    let mut out = String::new();
    flate2::read::DeflateDecoder::new(bytes(name)?).read_to_string(&mut out).ok()?;
    Some(out)
}

/// The names that begin and end like this.
pub fn names(start: &'static str, end: &'static str) -> impl Iterator<Item = &'static str> {
    files().keys().copied().filter(move |n| n.starts_with(start) && n.ends_with(end))
}
