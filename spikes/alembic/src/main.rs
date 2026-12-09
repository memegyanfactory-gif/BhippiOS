//! G0.9: read Alembic (Ogawa) archives with our own code: the container
//! (groups and data blocks, every offset bounds-checked) and the core
//! layer's object tree (names and schemas from the object headers). Prints
//! each archive's objects with their schema, e.g. `AbcGeom_PolyMesh_v1`.
//!
//!   alembic-spike <file.abc>...
//!
//! Layout (Alembic wiki "Ogawa specification" and the BSD-licensed C++
//! reference, read for the format only): magic `Ogawa`, a frozen byte
//! (0xFF), u16 version, u64 offset of the root group. A group is a u64 child
//! count followed by u64 child offsets; an offset with the top bit set is a
//! data block (u64 size, then bytes), else a group. Little-endian.

use std::fmt::Write as _;

const DATA_BIT: u64 = 1 << 63;

struct Archive<'a> {
    bytes: &'a [u8],
}

#[derive(Debug, Clone, Copy)]
enum Node {
    Group(u64),
    Data(u64),
}

impl<'a> Archive<'a> {
    fn open(bytes: &'a [u8]) -> Result<(Self, Node), String> {
        if bytes.len() < 16 || &bytes[..5] != b"Ogawa" {
            return Err("not an Ogawa archive (an HDF5 Alembic file, or not Alembic)".into());
        }
        let archive = Self { bytes };
        let root = archive.u64_at(8)?;
        Ok((archive, Node::Group(root)))
    }

    fn u64_at(&self, at: u64) -> Result<u64, String> {
        let at = usize::try_from(at).map_err(|_| "offset too large")?;
        let end = at.checked_add(8).ok_or("offset overflow")?;
        let b = self.bytes.get(at..end).ok_or_else(|| format!("offset {at} past the end"))?;
        Ok(u64::from_le_bytes(b.try_into().expect("8 bytes")))
    }

    fn children(&self, node: Node) -> Result<Vec<Node>, String> {
        let Node::Group(at) = node else { return Err("expected a group".into()) };
        if at == 0 {
            return Ok(Vec::new()); // the empty group
        }
        let count = self.u64_at(at)?;
        if count > (self.bytes.len() as u64) / 8 {
            return Err(format!("group at {at} claims {count} children"));
        }
        (0..count)
            .map(|i| {
                let raw = self.u64_at(at + 8 + i * 8)?;
                Ok(if raw & DATA_BIT != 0 { Node::Data(raw & !DATA_BIT) } else { Node::Group(raw) })
            })
            .collect()
    }

    fn data(&self, node: Node) -> Result<&'a [u8], String> {
        let Node::Data(at) = node else { return Err("expected data".into()) };
        if at == 0 {
            return Ok(&[]); // the empty data block
        }
        let size = self.u64_at(at)?;
        let start = usize::try_from(at + 8).map_err(|_| "offset too large")?;
        let end = start.checked_add(usize::try_from(size).map_err(|_| "size too large")?).ok_or("overflow")?;
        self.bytes.get(start..end).ok_or_else(|| format!("data at {at} ({size} bytes) past the end"))
    }
}

/// One child object named in an object's headers block.
struct ObjectHeader {
    name: String,
    metadata: String,
}

/// The headers block lists each child: u32 name length, name, u8 metadata
/// index (0xFF: inline u32 length + text follows), then 32 bytes of hashes
/// at the end of the block.
fn object_headers(data: &[u8], indexed: &[String]) -> Result<Vec<ObjectHeader>, String> {
    let body = data.len().checked_sub(32).ok_or("headers block too short")?;
    let mut at = 0usize;
    let mut out = Vec::new();
    let take = |at: &mut usize, n: usize| -> Result<&[u8], String> {
        let end = at.checked_add(n).filter(|e| *e <= body).ok_or("header runs past its block")?;
        let s = &data[*at..end];
        *at = end;
        Ok(s)
    };
    while at < body {
        let len = u32::from_le_bytes(take(&mut at, 4)?.try_into().expect("4")) as usize;
        let name = String::from_utf8_lossy(take(&mut at, len)?).into_owned();
        let index = take(&mut at, 1)?[0];
        let metadata = if index == 0xFF {
            let mlen = u32::from_le_bytes(take(&mut at, 4)?.try_into().expect("4")) as usize;
            String::from_utf8_lossy(take(&mut at, mlen)?).into_owned()
        } else {
            indexed.get(index as usize).cloned().unwrap_or_default()
        };
        out.push(ObjectHeader { name, metadata });
    }
    Ok(out)
}

/// Indexed metadata (root child 5): u8 length + text, repeated; index 0 is
/// the empty string.
fn indexed_metadata(data: &[u8]) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut at = 0;
    while at < data.len() {
        let len = data[at] as usize;
        at += 1;
        let end = (at + len).min(data.len());
        out.push(String::from_utf8_lossy(&data[at..end]).into_owned());
        at = end;
    }
    out
}

fn schema(metadata: &str) -> &str {
    metadata
        .split(';')
        .find_map(|kv| kv.strip_prefix("schema="))
        .unwrap_or("(no schema)")
}

/// An object group: children are its properties, its child objects, then
/// the headers data block naming those child objects.
fn walk(
    a: &Archive,
    group: Node,
    indexed: &[String],
    depth: usize,
    out: &mut String,
    counts: &mut std::collections::BTreeMap<String, usize>,
) -> Result<(), String> {
    let kids = a.children(group)?;
    let Some((&last, rest)) = kids.split_last() else { return Ok(()) };
    let headers = object_headers(a.data(last)?, indexed)?;
    // rest[0] is the properties compound; rest[1..] the child objects.
    for (header, child) in headers.iter().zip(rest.iter().skip(1)) {
        let s = schema(&header.metadata).to_string();
        let _ = writeln!(out, "{}{} [{}]", "  ".repeat(depth), header.name, s);
        *counts.entry(s).or_default() += 1;
        walk(a, *child, indexed, depth + 1, out, counts)?;
    }
    Ok(())
}

fn read(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (archive, root) = Archive::open(&bytes)?;
    let top = archive.children(root)?;
    // Root: [version, file version, top object, archive metadata,
    // time samplings, indexed metadata].
    let version = archive.data(*top.first().ok_or("empty archive")?)?;
    let indexed = top.get(5).map(|n| archive.data(*n)).transpose()?.map(indexed_metadata).unwrap_or_default();
    let mut tree = String::new();
    let mut counts = std::collections::BTreeMap::new();
    walk(&archive, *top.get(2).ok_or("no top object")?, &indexed, 1, &mut tree, &mut counts)?;
    Ok(format!(
        "{path}\n  core version bytes {:?}, schemas {:?}\n{tree}",
        version,
        counts
    ))
}

fn main() {
    let mut ok = 0;
    let files: Vec<String> = std::env::args().skip(1).collect();
    for f in &files {
        match read(f) {
            Ok(text) => {
                ok += 1;
                print!("{text}");
            }
            Err(e) => println!("{f}: ERROR {e}"),
        }
    }
    println!("read {ok} of {} archives", files.len());
}
