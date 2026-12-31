//! Files that lie in the program, packed by `build.rs`: one after the other,
//! how long the name is (two bytes), how long the file (four), the name, the
//! file. Settings are deflated, pictures as they were.

use std::io::Read;

pub(crate) struct Packed(pub &'static [u8]);

/// The vehicles' settings, their kits and pictures.
pub(crate) static VEHICLES: Packed =
    Packed(include_bytes!(concat!(env!("OUT_DIR"), "/vehicles.bin")));
/// The buildings' settings, their styles and kits.
pub(crate) static BUILDINGS: Packed =
    Packed(include_bytes!(concat!(env!("OUT_DIR"), "/buildings.bin")));
/// The plants' settings, their leaves and barks.
pub(crate) static PLANTS: Packed = Packed(include_bytes!(concat!(env!("OUT_DIR"), "/plants.bin")));
/// A small picture of each material.
pub(crate) static MATERIALS: Packed =
    Packed(include_bytes!(concat!(env!("OUT_DIR"), "/materials.bin")));

impl Packed {
    /// A file as it lies in the program.
    fn raw(&self, name: &str) -> Option<&'static [u8]> {
        let mut rest = self.0;
        loop {
            let (&[a, b, size @ ..], after) = rest.split_first_chunk::<6>()?;
            let (its, after) = after.split_at_checked(usize::from(u16::from_le_bytes([a, b])))?;
            let (file, after) = after.split_at_checked(u32::from_le_bytes(size) as usize)?;
            if its == name.as_bytes() {
                return Some(file);
            }
            rest = after;
        }
    }

    pub fn file(&self, name: &str) -> Option<Vec<u8>> {
        let bytes = self.raw(name)?;
        if !name.ends_with(".json") {
            return Some(bytes.to_vec());
        }
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(bytes).read_to_end(&mut out).ok()?;
        Some(out)
    }

    pub fn text(&self, name: &str) -> Result<String, String> {
        let bytes = self.file(name).ok_or_else(|| format!("{name} is not in the program"))?;
        String::from_utf8(bytes).map_err(|e| format!("{name}: {e}"))
    }

    /// The names that begin and end like this, without both.
    pub fn names_in(&self, folder: &str, end: &str) -> Vec<String> {
        let all = self.names(end).into_iter();
        all.filter_map(|n| n.strip_prefix(folder).map(str::to_string)).collect()
    }

    /// The names that end like this, without it.
    pub fn names(&self, end: &str) -> Vec<String> {
        let (mut rest, mut out) = (self.0, Vec::new());
        while let Some((&[a, b, size @ ..], after)) = rest.split_first_chunk::<6>() {
            let (its, after) = after.split_at(usize::from(u16::from_le_bytes([a, b])));
            rest = &after[u32::from_le_bytes(size) as usize..];
            out.extend(std::str::from_utf8(its).ok().and_then(|n| n.strip_suffix(end)));
        }
        out.into_iter().map(str::to_string).collect()
    }
}
