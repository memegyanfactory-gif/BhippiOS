//! The Ogawa container: a tree of groups and data blocks.
//!
//! Layout (Alembic wiki, "Ogawa specification"): the magic `Ogawa`, one
//! byte that is 0xFF once the writer finished the file, a u16 version and
//! the u64 offset of the root group. A group is a u64 child count followed
//! by that many u64 child offsets; an offset with its top bit set names a
//! data block (a u64 size, then the bytes), any other a group. Offset 0 is
//! the empty group or the empty data block. Everything is little-endian.
//!
//! Nothing here trusts the file: every offset and size is checked against
//! the bytes we hold, and nothing is allocated from a size the file gives.

/// Set in a child offset that names a data block.
pub(crate) const DATA_BIT: u64 = 1 << 63;

/// The first bytes of an HDF5 file (Alembic's layout before Ogawa).
const HDF5_MAGIC: &[u8] = b"\x89HDF\r\n\x1a\n";

/// A child of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Node {
    Group(u64),
    Data(u64),
}

/// A group whose child table is known to lie inside the file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Group {
    /// Where the group starts (0: the empty group); names it uniquely.
    pub at: u64,
    pub count: u64,
}

pub(crate) struct Ogawa<'a> {
    bytes: &'a [u8],
}

impl<'a> Ogawa<'a> {
    /// Checks the file header; gives the container and its root group.
    pub fn open(bytes: &'a [u8]) -> Result<(Self, Group), String> {
        if bytes.starts_with(HDF5_MAGIC) {
            return Err("This Alembic file uses the old HDF5 layout, which Bhippi does not read. \
                 Export it again as Ogawa (the default since 2013)."
                .into());
        }
        if bytes.len() < 16 || &bytes[..5] != b"Ogawa" {
            return Err("This is not an Alembic (Ogawa) file.".into());
        }
        if bytes[5] != 0xFF {
            return Err("This Alembic file was not finished by the program that wrote it.".into());
        }
        let ogawa = Self { bytes };
        let root = ogawa.group(Node::Group(ogawa.u64_at(8)?))?;
        Ok((ogawa, root))
    }

    pub fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn u64_at(&self, at: u64) -> Result<u64, String> {
        let b = usize::try_from(at)
            .ok()
            .and_then(|at| self.bytes.get(at..at.checked_add(8)?))
            .ok_or_else(|| format!("offset {at} is past the end of the file"))?;
        let mut raw = [0u8; 8];
        raw.copy_from_slice(b);
        Ok(u64::from_le_bytes(raw))
    }

    /// The group `node` names, its child table checked to be in the file.
    pub fn group(&self, node: Node) -> Result<Group, String> {
        let Node::Group(at) = node else { return Err("a group was expected, found data".into()) };
        if at == 0 {
            return Ok(Group { at, count: 0 });
        }
        let count = self.u64_at(at)?;
        // The table must fit between the count and the end of the file.
        let room = self.len().saturating_sub(at).saturating_sub(8) / 8;
        if count > room {
            return Err(format!("the group at {at} claims {count} children, past the end"));
        }
        Ok(Group { at, count })
    }

    /// Child `i` of a group.
    pub fn child(&self, group: Group, i: u64) -> Result<Node, String> {
        if i >= group.count {
            return Err(format!("the group at {} has no child {i}", group.at));
        }
        // In range: `group` checked that the whole table is inside the file.
        let raw = self.u64_at(group.at + 8 + i * 8)?;
        Ok(if raw & DATA_BIT != 0 { Node::Data(raw & !DATA_BIT) } else { Node::Group(raw) })
    }

    /// The bytes of the data block `node` names.
    pub fn data(&self, node: Node) -> Result<&'a [u8], String> {
        let Node::Data(at) = node else { return Err("data was expected, found a group".into()) };
        if at == 0 {
            return Ok(&[]);
        }
        let size = self.u64_at(at)?;
        let bytes: &'a [u8] = self.bytes;
        at.checked_add(8)
            .and_then(|start| Some((usize::try_from(start).ok()?, usize::try_from(size).ok()?)))
            .and_then(|(start, size)| bytes.get(start..start.checked_add(size)?))
            .ok_or_else(|| format!("the data block at {at} ({size} bytes) runs past the end"))
    }
}
