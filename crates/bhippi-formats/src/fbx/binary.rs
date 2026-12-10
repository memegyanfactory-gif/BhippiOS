//! Binary FBX: a 27-byte header (magic, 0x1A, an endianness byte, version), then
//! node records. Each record holds its end offset, its property count and
//! the byte length of its properties, its name, its properties and nested
//! records ending in a null record (end offset and name length both zero).
//! From version 7500 the three record header fields are 64-bit. Arrays may
//! be zlib-compressed. Big-endian files (an endianness byte of 1) are read
//! too. Unknown property types are skipped using the properties' length.
//! A record whose end offset is zero is read up to its null record. Every
//! read is bounds-checked; sizes are capped so a damaged file cannot make
//! the reader allocate without limit.

use std::io::Read as _;

use super::node::{Node, Value};

pub const MAGIC: &[u8] = b"Kaydara FBX Binary  \x00";
/// The largest decoded array accepted (elements), against hostile files.
const MAX_ARRAY: usize = 1 << 28;
/// Nesting deeper than this is a damaged file.
const MAX_DEPTH: usize = 64;

pub struct Parsed {
    pub version: u32,
    pub root: Node,
}

pub fn parse(data: &[u8]) -> Result<Parsed, String> {
    if data.len() < 27 || !data.starts_with(MAGIC) {
        return Err("not a binary FBX file".into());
    }
    // Byte 21 is 0x1A; byte 22 is the endianness; 23..27 the version.
    let big = data[22] != 0;
    let word: [u8; 4] = data[23..27].try_into().expect("4 bytes");
    let version = if big { u32::from_be_bytes(word) } else { u32::from_le_bytes(word) };
    let mut r = Reader { data, pos: 27, wide: version >= 7500, big };
    let mut root = Node::default();
    loop {
        match r.record(0) {
            Ok(Some(node)) => root.children.push(node),
            Ok(None) => break,
            // A damaged record: keep what was read before it.
            Err(e) if root.children.is_empty() => return Err(e),
            Err(_) => break,
        }
    }
    Ok(Parsed { version, root })
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    wide: bool,
    big: bool,
}

macro_rules! num {
    ($self:ident, $t:ty, $n:expr) => {{
        let b: [u8; $n] = $self.take($n)?.try_into().expect("size");
        if $self.big { <$t>::from_be_bytes(b) } else { <$t>::from_le_bytes(b) }
    }};
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.data.len())
            .ok_or("the file ends early")?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(num!(self, u32, 4))
    }

    fn word(&mut self) -> Result<u64, String> {
        if self.wide { Ok(num!(self, u64, 8)) } else { self.u32().map(u64::from) }
    }

    /// One record, or `None` at a null record (or the end of the data).
    fn record(&mut self, depth: usize) -> Result<Option<Node>, String> {
        if depth > MAX_DEPTH {
            return Err("nodes nested too deeply".into());
        }
        let header = if self.wide { 25 } else { 13 };
        if self.pos + header > self.data.len() {
            return Ok(None);
        }
        let end = self.word()?;
        let count = self.word()?;
        let values_len = self.word()?;
        let name_len = self.u8()? as usize;
        if end == 0 && name_len == 0 {
            return Ok(None);
        }
        let end = usize::try_from(end).unwrap_or(0);
        // A zero end offset, or one outside the file (a damaged record):
        // read the children up to their null record instead.
        let known_end = end != 0 && end <= self.data.len() && end >= self.pos;
        let name = super::node::decode_text(self.take(name_len)?);
        let mut node = Node { name, ..Default::default() };
        let values_end = usize::try_from(values_len)
            .ok()
            .and_then(|l| self.pos.checked_add(l))
            .filter(|&e| e <= self.data.len())
            .ok_or("a node's properties run past the file")?;
        if count > values_len {
            return Err("a node claims more properties than it has room for".into());
        }
        for _ in 0..count {
            match self.value()? {
                Some(v) => node.values.push(v),
                None => break, // an unknown type: skip the rest
            }
        }
        self.pos = values_end;
        let limit = if known_end { end } else { self.data.len() };
        while self.pos < limit {
            match self.record(depth + 1) {
                Ok(Some(child)) => node.children.push(child),
                Ok(None) => break,
                // A damaged child: keep its siblings read so far.
                Err(_) if known_end => break,
                Err(e) => return Err(e),
            }
        }
        if known_end {
            self.pos = end;
        }
        Ok(Some(node))
    }

    /// One property value; `None` for a type this reader does not know.
    fn value(&mut self) -> Result<Option<Value>, String> {
        let kind = self.u8()?;
        Ok(Some(match kind {
            b'Y' => Value::Int(i64::from(num!(self, i16, 2))),
            // One byte: a boolean, or a character (extrapolation types are letters).
            b'C' => match self.u8()? {
                b @ 0..=1 => Value::Bool(b != 0),
                b => Value::Int(i64::from(b)),
            },
            b'I' => Value::Int(i64::from(num!(self, i32, 4))),
            b'F' => Value::Float(f64::from(num!(self, f32, 4))),
            b'D' => Value::Float(num!(self, f64, 8)),
            b'L' => Value::Int(num!(self, i64, 8)),
            b'S' => {
                let n = self.u32()? as usize;
                Value::String(super::node::decode_text(self.take(n)?))
            }
            b'R' => {
                let n = self.u32()? as usize;
                Value::Bytes(self.take(n)?.to_vec())
            }
            b'f' | b'd' | b'l' | b'i' | b'b' | b'c' => self.array(kind)?,
            _ => return Ok(None),
        }))
    }

    fn array(&mut self, kind: u8) -> Result<Value, String> {
        let len = self.u32()? as usize;
        let encoding = self.u32()?;
        let stored = self.u32()? as usize;
        let raw = self.take(stored)?;
        let elem = match kind {
            b'f' | b'i' => 4,
            b'd' | b'l' => 8,
            _ => 1,
        };
        if len > MAX_ARRAY {
            return Err("an array is too large".into());
        }
        let want = len.checked_mul(elem).ok_or("array size overflow")?;
        let bytes: std::borrow::Cow<[u8]> = match encoding {
            0 => std::borrow::Cow::Borrowed(raw),
            1 => {
                let mut out = Vec::with_capacity(want.min(64 << 20));
                flate2::read::ZlibDecoder::new(raw)
                    .take(want as u64)
                    .read_to_end(&mut out)
                    .map_err(|e| format!("a compressed array is damaged: {e}"))?;
                std::borrow::Cow::Owned(out)
            }
            other => return Err(format!("unknown array encoding {other}")),
        };
        if bytes.len() < want {
            return Err("an array is shorter than it says".into());
        }
        let bytes = &bytes[..want];
        let big = self.big;
        macro_rules! conv {
            ($t:ty, $n:expr) => {
                bytes.chunks_exact($n).map(move |c| {
                    let b: [u8; $n] = c.try_into().expect("size");
                    if big { <$t>::from_be_bytes(b) } else { <$t>::from_le_bytes(b) }
                })
            };
        }
        Ok(match kind {
            b'f' => Value::Floats(conv!(f32, 4).map(f64::from).collect()),
            b'd' => Value::Floats(conv!(f64, 8).collect()),
            b'i' => Value::Ints(conv!(i32, 4).map(i64::from).collect()),
            b'l' => Value::Ints(conv!(i64, 8).collect()),
            _ => Value::Bools(bytes.iter().map(|&b| b != 0).collect()),
        })
    }
}
