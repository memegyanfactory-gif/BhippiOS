//! Alembic's core layer on top of the Ogawa container: the archive's parts,
//! time samplings, indexed metadata, object headers, property headers
//! (bit-packed) and property samples (scalar or array, each behind a
//! 16-byte digest).
//!
//! Layout, from the Alembic documentation and by checking real archives:
//!
//! * Root group: data (archive version), data (library version), group (the
//!   top object), data (archive metadata), data (time samplings), data
//!   (indexed metadata).
//! * Object group: group (its properties, a compound), one group per child
//!   object, then data: the children's headers followed by 32 bytes of hashes.
//! * Compound property group: one group per property, then data: their headers.
//! * Scalar property group: one data block per stored sample.
//! * Array property group: two data blocks per stored sample (values,
//!   dimensions).

use std::cell::Cell;

use super::ogawa::{Group, Node, Ogawa};

/// Bytes of digest in front of every sample.
const DIGEST: usize = 16;

/// A cycle length at or above this marks times given one by one (acyclic).
const ACYCLIC: f64 = 1.0e300;

/// How a property's samples are placed in time.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeSampling {
    /// Seconds per cycle; `None` when every sample has its own time.
    pub time_per_cycle: Option<f64>,
    /// The times of one cycle's samples (one time: evenly spaced samples).
    pub times: Vec<f64>,
}

impl TimeSampling {
    /// Samples per second, when the samples are evenly spaced.
    pub fn rate(&self) -> Option<f64> {
        let cycle = self.time_per_cycle?;
        (self.times.len() == 1 && cycle > 0.0 && cycle.is_finite()).then(|| 1.0 / cycle)
    }

    /// The time of the first sample, in seconds.
    pub fn start(&self) -> f64 {
        self.times.first().copied().filter(|t| t.is_finite()).unwrap_or(0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PropKind {
    Compound,
    Scalar,
    Array,
}

/// One property as its parent compound's headers describe it.
#[derive(Debug, Clone)]
pub(crate) struct PropHeader {
    pub name: String,
    pub kind: PropKind,
    /// Plain-old-data type number (see [`pod_size`]).
    pub pod: u8,
    /// Values per element (3 for a point).
    pub extent: u8,
    /// How many samples the property has.
    pub samples: u32,
    pub first_changed: u32,
    pub last_changed: u32,
    pub time_sampling: u32,
    pub metadata: String,
}

/// Bytes of one value of a plain-old-data type; `None` for text and
/// unknown types. 0 bool, 1 u8, 2 i8, 3 u16, 4 i16, 5 u32, 6 i32, 7 u64,
/// 8 i64, 9 f16, 10 f32, 11 f64.
pub(crate) fn pod_size(pod: u8) -> Option<usize> {
    Some(match pod {
        0..=2 => 1,
        3 | 4 | 9 => 2,
        5 | 6 | 10 => 4,
        7 | 8 | 11 => 8,
        _ => return None,
    })
}

/// A compound property: its group and its children's headers.
pub(crate) struct Compound {
    group: Group,
    pub headers: Vec<PropHeader>,
}

impl Compound {
    pub fn find(&self, name: &str) -> Option<(u64, &PropHeader)> {
        self.headers.iter().position(|h| h.name == name).map(|i| (i as u64, &self.headers[i]))
    }
}

/// One sample's values, still in the file's bytes.
#[derive(Clone, Copy)]
pub(crate) struct Sample<'a> {
    pub pod: u8,
    pub extent: usize,
    bytes: &'a [u8],
}

impl<'a> Sample<'a> {
    fn value_size(&self) -> usize {
        pod_size(self.pod).unwrap_or(1)
    }

    /// How many values (not elements) the sample holds.
    pub fn values(&self) -> usize {
        self.bytes.len() / self.value_size()
    }

    /// How many elements (groups of `extent` values) the sample holds.
    pub fn elements(&self) -> usize {
        self.values() / self.extent.max(1)
    }

    /// Every value as a float; nothing for text.
    pub fn floats(&self) -> impl Iterator<Item = f64> + 'a {
        let pod = self.pod;
        let size = if pod_size(pod).is_some() { self.value_size() } else { usize::MAX };
        self.bytes.chunks_exact(size).map(move |b| match pod {
            0 | 1 => f64::from(b[0]),
            2 => f64::from(b[0] as i8),
            3 => f64::from(u16::from_le_bytes([b[0], b[1]])),
            4 => f64::from(i16::from_le_bytes([b[0], b[1]])),
            5 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            6 => f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            7 => u64::from_le_bytes(eight(b)) as f64,
            8 => i64::from_le_bytes(eight(b)) as f64,
            9 => half_to_f64(u16::from_le_bytes([b[0], b[1]])),
            10 => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            _ => f64::from_le_bytes(eight(b)),
        })
    }

    /// Every value as an integer; nothing for floats and text.
    pub fn ints(&self) -> impl Iterator<Item = i64> + 'a {
        let pod = self.pod;
        let size = if pod <= 8 { self.value_size() } else { usize::MAX };
        self.bytes.chunks_exact(size).map(move |b| match pod {
            0 | 1 => i64::from(b[0]),
            2 => i64::from(b[0] as i8),
            3 => i64::from(u16::from_le_bytes([b[0], b[1]])),
            4 => i64::from(i16::from_le_bytes([b[0], b[1]])),
            5 => i64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            6 => i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            // Numbers above i64::MAX are no index we could use; they become -1.
            7 => i64::try_from(u64::from_le_bytes(eight(b))).unwrap_or(-1),
            _ => i64::from_le_bytes(eight(b)),
        })
    }
}

fn eight(b: &[u8]) -> [u8; 8] {
    let mut raw = [0u8; 8];
    raw.copy_from_slice(&b[..8]);
    raw
}

/// An IEEE half float as f64.
fn half_to_f64(h: u16) -> f64 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1F);
    let frac = f64::from(h & 0x3FF);
    sign * match exp {
        0 => frac * 2f64.powi(-24),
        31 if frac == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        _ => (1.0 + frac / 1024.0) * 2f64.powi(exp - 15),
    }
}

/// A child object as its parent's headers name it.
pub(crate) struct ObjectHeader {
    pub name: String,
    pub metadata: String,
}

/// Reads bytes off the front of a block, refusing to run past it.
struct Cursor<'a> {
    data: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if n > self.data.len() {
            return Err("a header runs past the end of its block".into());
        }
        let (head, rest) = self.data.split_at(n);
        self.data = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A number stored in 1, 2 or 4 bytes, as the header's size hint says.
    fn sized(&mut self, hint: u32) -> Result<u32, String> {
        match hint {
            0 => self.u8().map(u32::from),
            1 => {
                let b = self.take(2)?;
                Ok(u32::from(u16::from_le_bytes([b[0], b[1]])))
            }
            2 => self.u32(),
            _ => Err("a property header has a size it cannot have".into()),
        }
    }

    fn text(&mut self, len: usize) -> Result<String, String> {
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
}

/// The value of `key` in a metadata string (`key=value;key=value`).
pub(crate) fn meta<'m>(metadata: &'m str, key: &str) -> Option<&'m str> {
    metadata.split(';').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

pub(crate) struct Core<'a> {
    pub ogawa: Ogawa<'a>,
    indexed: Vec<String>,
    pub time_samplings: Vec<TimeSampling>,
    /// The archive's own metadata (the application that wrote it, …).
    pub metadata: String,
    pub top: Group,
    /// Header bytes we may still parse. A file whose groups all point at
    /// the same big block would otherwise make us parse it again and again.
    work: Cell<u64>,
}

impl<'a> Core<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        let (ogawa, root) = Ogawa::open(bytes)?;
        if root.count < 3 {
            return Err("The Alembic file has no objects (its root is incomplete).".into());
        }
        let top = ogawa.group(ogawa.child(root, 2)?)?;
        let part = |i: u64| -> Result<&'a [u8], String> {
            if i < root.count { ogawa.data(ogawa.child(root, i)?) } else { Ok(&[]) }
        };
        let metadata = String::from_utf8_lossy(part(3)?).into_owned();
        let time_samplings = time_samplings(part(4)?);
        let indexed = indexed_metadata(part(5)?);
        let work = Cell::new(ogawa.len().saturating_mul(16).saturating_add(1 << 20));
        Ok(Self { ogawa, indexed, time_samplings, metadata, top, work })
    }

    fn charge(&self, bytes: usize) -> Result<(), String> {
        let left =
            self.work.get().checked_sub(bytes as u64).ok_or(
                "the file's headers repeat far more than a real archive's; reading stopped",
            )?;
        self.work.set(left);
        Ok(())
    }

    fn indexed(&self, index: usize) -> String {
        self.indexed.get(index).cloned().unwrap_or_default()
    }

    /// The headers of an object's children, in order. The object's group
    /// must have at least one child (its last child is the headers block).
    pub fn object_headers(&self, object: Group) -> Result<Vec<ObjectHeader>, String> {
        let Some(last) = object.count.checked_sub(1) else { return Ok(Vec::new()) };
        let data = self.ogawa.data(self.ogawa.child(object, last)?)?;
        self.charge(data.len())?;
        // The block ends with two 16-byte hashes.
        let body = data.len().checked_sub(32).ok_or("an object's headers block is too short")?;
        let mut cur = Cursor { data: &data[..body] };
        let mut out = Vec::new();
        while !cur.data.is_empty() {
            let len = cur.u32()? as usize;
            let name = cur.text(len)?;
            let index = cur.u8()?;
            let metadata = if index == 0xFF {
                let len = cur.u32()? as usize;
                cur.text(len)?
            } else {
                self.indexed(usize::from(index))
            };
            out.push(ObjectHeader { name, metadata });
        }
        Ok(out)
    }

    /// The compound property stored in `node` (a group).
    pub fn compound(&self, node: Node) -> Result<Compound, String> {
        let group = self.ogawa.group(node)?;
        let Some(last) = group.count.checked_sub(1) else {
            return Ok(Compound { group, headers: Vec::new() });
        };
        let data = self.ogawa.data(self.ogawa.child(group, last)?)?;
        self.charge(data.len())?;
        let mut cur = Cursor { data };
        let mut headers = Vec::new();
        while !cur.data.is_empty() {
            headers.push(self.property_header(&mut cur)?);
        }
        Ok(Compound { group, headers })
    }

    /// One bit-packed property header. The first u32 holds: bits 0-1 the
    /// kind (0 compound, 1 scalar, 2 or 3 array), bits 2-3 the width of the
    /// numbers that follow, bits 4-7 the data type, bit 8 "a time sampling
    /// index follows", bit 9 "first and last changed sample follow", bit 11
    /// "every sample is the same", bits 12-19 the extent, bits 20-27 the
    /// metadata index (0xFF: the text follows the name).
    fn property_header(&self, cur: &mut Cursor) -> Result<PropHeader, String> {
        let info = cur.u32()?;
        let hint = (info >> 2) & 3;
        let kind = match info & 3 {
            0 => PropKind::Compound,
            1 => PropKind::Scalar,
            _ => PropKind::Array,
        };
        let mut h = PropHeader {
            name: String::new(),
            kind,
            pod: ((info >> 4) & 0xF) as u8,
            extent: ((info >> 12) & 0xFF) as u8,
            samples: 0,
            first_changed: 0,
            last_changed: 0,
            time_sampling: 0,
            metadata: String::new(),
        };
        if kind != PropKind::Compound {
            h.samples = cur.sized(hint)?;
            if info & 0x200 != 0 {
                h.first_changed = cur.sized(hint)?;
                h.last_changed = cur.sized(hint)?;
            } else if info & 0x800 == 0 {
                h.first_changed = 1;
                h.last_changed = h.samples.saturating_sub(1);
            }
            if info & 0x100 != 0 {
                h.time_sampling = cur.sized(hint)?;
            }
        }
        let len = cur.sized(hint)? as usize;
        h.name = cur.text(len)?;
        let index = (info >> 20) & 0xFF;
        h.metadata = if index == 0xFF {
            let len = cur.sized(hint)? as usize;
            cur.text(len)?
        } else {
            self.indexed(index as usize)
        };
        Ok(h)
    }

    /// The compound child `name` of `parent`, when it has one.
    pub fn sub(&self, parent: &Compound, name: &str) -> Result<Option<Compound>, String> {
        match parent.find(name) {
            Some((i, h)) if h.kind == PropKind::Compound => {
                Ok(Some(self.compound(self.ogawa.child(parent.group, i)?)?))
            }
            _ => Ok(None),
        }
    }

    /// Sample `index` of the scalar or array property `name` of `parent`;
    /// `None` when there is no such property or it has no samples.
    pub fn sample(
        &self,
        parent: &Compound,
        name: &str,
        index: u32,
    ) -> Result<Option<Sample<'a>>, String> {
        let Some((i, h)) = parent.find(name) else { return Ok(None) };
        if h.kind == PropKind::Compound || h.samples == 0 {
            return Ok(None);
        }
        let Some(size) = pod_size(h.pod) else { return Ok(None) };
        let group = self.ogawa.group(self.ogawa.child(parent.group, i)?)?;
        // Samples before the first change share sample 0; those after the
        // last change share the last stored one.
        let index = index.min(h.samples - 1);
        let stored = if index < h.first_changed || (h.first_changed == 0 && h.last_changed == 0) {
            0
        } else if index >= h.last_changed {
            u64::from(h.last_changed.saturating_sub(h.first_changed)) + 1
        } else {
            u64::from(index - h.first_changed) + 1
        };
        let extent = usize::from(h.extent).max(1);
        let (values, dims) = match h.kind {
            PropKind::Scalar => (stored, None),
            _ => (stored * 2, Some(stored * 2 + 1)),
        };
        let data = self.ogawa.data(self.ogawa.child(group, values)?)?;
        let mut bytes = data.get(DIGEST..).unwrap_or(&[]);
        match dims {
            None => bytes = bytes.get(..extent * size).ok_or("a scalar sample is too short")?,
            Some(dims) if dims < group.count => {
                // Dimensions, when given, say how many elements there are;
                // never more than the bytes hold.
                let dims = self.ogawa.data(self.ogawa.child(group, dims)?)?;
                if !dims.is_empty() {
                    let count = dims
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .map(|d| u64::from_le_bytes(*d))
                        .fold(1u64, u64::saturating_mul);
                    let want =
                        usize::try_from(count).unwrap_or(usize::MAX).saturating_mul(extent * size);
                    bytes = &bytes[..want.min(bytes.len())];
                }
            }
            Some(_) => {}
        }
        Ok(Some(Sample { pod: h.pod, extent, bytes }))
    }
}

/// The archive's time samplings: for each, u32 (highest sample count using
/// it), f64 seconds per cycle, u32 count, then that many f64 times.
fn time_samplings(data: &[u8]) -> Vec<TimeSampling> {
    let mut out = Vec::new();
    let mut rest = data;
    while rest.len() >= 16 {
        let cycle = f64::from_le_bytes(eight(&rest[4..12]));
        let count = u32::from_le_bytes([rest[12], rest[13], rest[14], rest[15]]) as usize;
        rest = &rest[16..];
        // No more times than the block still holds.
        let count = count.min(rest.len() / 8);
        let times = rest[..count * 8].as_chunks::<8>().0.iter().map(|b| f64::from_le_bytes(*b));
        out.push(TimeSampling {
            time_per_cycle: (cycle.is_finite() && cycle < ACYCLIC).then_some(cycle),
            times: times.collect(),
        });
        rest = &rest[count * 8..];
    }
    out
}

/// Metadata strings that headers name by number: u8 length and text,
/// repeated; number 0 is the empty string.
fn indexed_metadata(data: &[u8]) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut rest = data;
    while let Some((&len, tail)) = rest.split_first() {
        let len = usize::from(len).min(tail.len());
        out.push(String::from_utf8_lossy(&tail[..len]).into_owned());
        rest = &tail[len..];
    }
    out
}
