//! Binary FBX output: the reverse of `binary.rs`. A file is the 27-byte
//! header (magic, 0x1A, a zero endianness byte, the version), the top-level
//! node records, a null record, and the footer (a 16-byte id, four zero
//! bytes and zero padding up to a multiple of 16, the version again, 120
//! zero bytes and a closing 16-byte mark).
//!
//! A node record holds its absolute end offset, its property count, the
//! byte length of its properties, its name (one length byte), the
//! properties and its nested records closed by a null record. The three
//! header fields are 32-bit up to FBX 7.4 and 64-bit from 7.5. Arrays are
//! zlib-compressed when that makes them smaller. Everything is
//! little-endian. The same input always gives the same bytes.

use std::io::Write as _;

use super::binary::MAGIC;

/// The file id and footer id that go with [`CREATION_TIME`] (the three are
/// tied together in files written by the FBX SDK; this fixed set is what
/// files stamped 1970-01-01 10:00:00 carry, as seen in the corpus).
pub(super) const FILE_ID: [u8; 16] = [
    0x28, 0xb3, 0x2a, 0xeb, 0xb6, 0x24, 0xcc, 0xc2, 0xbf, 0xc8, 0xb0, 0x2a, 0xa9, 0x2b, 0xfc, 0xf1,
];
pub(super) const CREATION_TIME: &str = "1970-01-01 10:00:00:000";
const FOOTER_ID: [u8; 16] = [
    0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e,
];
/// The last 16 bytes of every binary FBX file.
const FOOTER_END: [u8; 16] = [
    0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b,
];
/// Arrays of at least this many bytes are compressed (when that helps).
const COMPRESS_FROM: usize = 128;

/// One property value, with the exact type it is stored as.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Prop {
    Bool(bool),
    I32(i32),
    I64(i64),
    F64(f64),
    Str(String),
    Raw(Vec<u8>),
    F64s(Vec<f64>),
    F32s(Vec<f32>),
    I32s(Vec<i32>),
    I64s(Vec<i64>),
}

impl From<bool> for Prop {
    fn from(v: bool) -> Self {
        Prop::Bool(v)
    }
}

impl From<i32> for Prop {
    fn from(v: i32) -> Self {
        Prop::I32(v)
    }
}

impl From<i64> for Prop {
    fn from(v: i64) -> Self {
        Prop::I64(v)
    }
}

impl From<f64> for Prop {
    fn from(v: f64) -> Self {
        Prop::F64(v)
    }
}

impl From<&str> for Prop {
    fn from(v: &str) -> Self {
        Prop::Str(v.to_string())
    }
}

impl From<String> for Prop {
    fn from(v: String) -> Self {
        Prop::Str(v)
    }
}

/// A node record to write.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Rec {
    pub name: String,
    pub props: Vec<Prop>,
    pub children: Vec<Rec>,
}

impl Rec {
    pub fn new(name: &str) -> Self {
        Self { name: name.to_string(), ..Self::default() }
    }

    /// A record with one property.
    pub fn leaf(name: &str, prop: impl Into<Prop>) -> Self {
        Self::new(name).p(prop)
    }

    pub fn p(mut self, prop: impl Into<Prop>) -> Self {
        self.props.push(prop.into());
        self
    }

    pub fn c(mut self, child: Rec) -> Self {
        self.children.push(child);
        self
    }

    pub fn push(&mut self, child: Rec) {
        self.children.push(child);
    }
}

/// The whole file for these top-level records. `version` is 7400 or 7500
/// (any version from 7500 uses the 64-bit record header).
pub(super) fn encode(version: u32, top: &[Rec]) -> Result<Vec<u8>, String> {
    let wide = version >= 7500;
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&[0x1a, 0x00]);
    out.extend_from_slice(&version.to_le_bytes());
    for rec in top {
        record(&mut out, rec, wide)?;
    }
    null_record(&mut out, wide);
    out.extend_from_slice(&FOOTER_ID);
    out.extend_from_slice(&[0; 4]);
    let pad = match out.len() % 16 {
        0 => 16,
        r => 16 - r,
    };
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(&version.to_le_bytes());
    out.resize(out.len() + 120, 0);
    out.extend_from_slice(&FOOTER_END);
    Ok(out)
}

fn null_record(out: &mut Vec<u8>, wide: bool) {
    out.resize(out.len() + if wide { 25 } else { 13 }, 0);
}

fn word(out: &mut [u8], at: usize, v: usize, wide: bool) -> Result<(), String> {
    if wide {
        out[at..at + 8].copy_from_slice(&(v as u64).to_le_bytes());
    } else {
        let v = u32::try_from(v)
            .map_err(|_| "the file is too large for FBX 7.4 (4 GB); write FBX 7.5".to_string())?;
        out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    Ok(())
}

fn record(out: &mut Vec<u8>, rec: &Rec, wide: bool) -> Result<(), String> {
    let w = if wide { 8 } else { 4 };
    let start = out.len();
    out.resize(start + 3 * w, 0);
    let name = rec.name.as_bytes();
    let name_len =
        u8::try_from(name.len()).map_err(|_| format!("node name too long: {}", rec.name))?;
    out.push(name_len);
    out.extend_from_slice(name);
    let props_start = out.len();
    for p in &rec.props {
        prop(out, p)?;
    }
    let props_len = out.len() - props_start;
    for child in &rec.children {
        record(out, child, wide)?;
    }
    // A list of nested records is closed by a null record; so is a node
    // with nothing in it at all (as in files from the FBX SDK).
    if !rec.children.is_empty() || rec.props.is_empty() {
        null_record(out, wide);
    }
    let end = out.len();
    word(out, start, end, wide)?;
    word(out, start + w, rec.props.len(), wide)?;
    word(out, start + 2 * w, props_len, wide)
}

fn len32(n: usize) -> Result<[u8; 4], String> {
    u32::try_from(n).map(u32::to_le_bytes).map_err(|_| "a value is larger than 4 GB".to_string())
}

fn prop(out: &mut Vec<u8>, p: &Prop) -> Result<(), String> {
    match p {
        Prop::Bool(b) => out.extend_from_slice(&[b'C', u8::from(*b)]),
        Prop::I32(v) => {
            out.push(b'I');
            out.extend_from_slice(&v.to_le_bytes());
        }
        Prop::I64(v) => {
            out.push(b'L');
            out.extend_from_slice(&v.to_le_bytes());
        }
        Prop::F64(v) => {
            out.push(b'D');
            out.extend_from_slice(&v.to_le_bytes());
        }
        Prop::Str(s) => {
            out.push(b'S');
            out.extend_from_slice(&len32(s.len())?);
            out.extend_from_slice(s.as_bytes());
        }
        Prop::Raw(b) => {
            out.push(b'R');
            out.extend_from_slice(&len32(b.len())?);
            out.extend_from_slice(b);
        }
        Prop::F64s(v) => {
            let raw: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            array(out, b'd', v.len(), &raw)?;
        }
        Prop::F32s(v) => {
            let raw: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            array(out, b'f', v.len(), &raw)?;
        }
        Prop::I32s(v) => {
            let raw: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            array(out, b'i', v.len(), &raw)?;
        }
        Prop::I64s(v) => {
            let raw: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            array(out, b'l', v.len(), &raw)?;
        }
    }
    Ok(())
}

/// An array: its type letter, element count, encoding (0 plain, 1 zlib),
/// stored byte length, then the bytes.
fn array(out: &mut Vec<u8>, kind: u8, count: usize, raw: &[u8]) -> Result<(), String> {
    out.push(kind);
    out.extend_from_slice(&len32(count)?);
    let packed = (raw.len() >= COMPRESS_FROM).then(|| compress(raw)).flatten();
    match packed.filter(|z| z.len() < raw.len()) {
        Some(z) => {
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&len32(z.len())?);
            out.extend_from_slice(&z);
        }
        None => {
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&len32(raw.len())?);
            out.extend_from_slice(raw);
        }
    }
    Ok(())
}

fn compress(raw: &[u8]) -> Option<Vec<u8>> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(raw).ok()?;
    z.finish().ok()
}

#[cfg(test)]
mod tests {
    use super::super::binary;
    use super::super::node::Value;
    use super::*;

    fn sample() -> Vec<Rec> {
        vec![
            Rec::new("Empty"),
            Rec::new("Values")
                .p(true)
                .p(-7)
                .p(1i64 << 40)
                .p(0.25)
                .p("näme\u{0}\u{1}Model")
                .p(Prop::Raw(vec![1, 2, 3]))
                .c(Rec::leaf("Small", Prop::I32s(vec![1, -2, 3])))
                .c(Rec::leaf("Big", Prop::F64s((0..500).map(|i| f64::from(i % 7)).collect())))
                .c(Rec::leaf("Longs", Prop::I64s(vec![i64::MIN, 0, i64::MAX])))
                .c(Rec::leaf("Singles", Prop::F32s(vec![0.5, -1.5]))),
        ]
    }

    /// Both record widths are read back by our own parser with every value intact.
    #[test]
    fn records_read_back_in_both_widths() {
        for version in [7400, 7500] {
            let bytes = encode(version, &sample()).unwrap();
            let parsed = binary::parse(&bytes).unwrap();
            assert_eq!(parsed.version, version);
            let root = parsed.root;
            assert_eq!(root.children.len(), 2, "version {version}");
            assert_eq!(root.children[0].name, "Empty");
            let v = &root.children[1];
            assert_eq!(
                v.values,
                vec![
                    Value::Bool(true),
                    Value::Int(-7),
                    Value::Int(1 << 40),
                    Value::Float(0.25),
                    Value::String("näme\u{0}\u{1}Model".into()),
                    Value::Bytes(vec![1, 2, 3]),
                ]
            );
            assert_eq!(v.child_ints("Small"), vec![1, -2, 3]);
            let big = v.child_floats("Big");
            assert_eq!(big.len(), 500);
            assert_eq!(big[13], 6.0);
            assert_eq!(v.child_ints("Longs"), vec![i64::MIN, 0, i64::MAX]);
            assert_eq!(v.child_floats("Singles"), vec![0.5, -1.5]);
        }
    }

    /// Header, footer and padding are where the format puts them, and a
    /// repetitive array is stored compressed.
    #[test]
    fn header_footer_and_compression() {
        for (version, null) in [(7400u32, 13usize), (7500, 25)] {
            let bytes = encode(version, &sample()).unwrap();
            assert_eq!(&bytes[..21], MAGIC);
            assert_eq!(&bytes[21..23], &[0x1a, 0x00]);
            assert_eq!(&bytes[23..27], &version.to_le_bytes());
            let n = bytes.len();
            assert_eq!(&bytes[n - 16..], &FOOTER_END);
            assert!(bytes[n - 136..n - 16].iter().all(|&b| b == 0));
            assert_eq!(&bytes[n - 140..n - 136], &version.to_le_bytes());
            // The version field starts on a multiple of 16, after 5 to 20 zero bytes.
            assert_eq!((n - 140) % 16, 0);
            let id = bytes.windows(16).rposition(|w| w == FOOTER_ID).unwrap();
            let zeros = n - 140 - (id + 16);
            assert!((5..=20).contains(&zeros), "{zeros}");
            assert!(bytes[id + 16..n - 140].iter().all(|&b| b == 0));
            // The null record closing the top level sits right before the footer id.
            assert!(bytes[id - null..id].iter().all(|&b| b == 0));
            // "Big" is 4000 bytes plain; compressed it is far smaller.
            assert!(n < 1500, "{n}");
        }
    }
}
