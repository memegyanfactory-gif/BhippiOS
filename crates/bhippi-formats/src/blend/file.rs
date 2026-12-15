//! The container of a `.blend` file: blocks of C structs, and the catalogue
//! (SDNA) that says what fields those structs had in the Blender that wrote
//! the file. Reading goes by field name, so one reader serves every version.
//!
//! Nothing here trusts the file: every read is checked and gives `None`, an
//! empty list or a default when the file does not have it.

use std::collections::HashMap;
use std::io::Read;

use crate::ReadError;

/// A packed file may not unpack to more than this.
const MAX_UNPACKED: u64 = 2 << 30;
const MAX_NAMES: usize = 1 << 20;

/// One block: an array of structs (or raw bytes) that had an address in
/// Blender's memory, which pointers in other blocks name.
#[derive(Debug, Clone, Copy)]
pub struct Block {
    pub code: [u8; 4],
    pub address: u64,
    pub sdna: usize,
    pub count: usize,
    pub start: usize,
    pub len: usize,
    /// The data-block (`OB`, `ME`, …) this one was written with.
    pub owner: usize,
}

#[derive(Debug, Clone)]
struct Field {
    name: String,
    pointer: bool,
    kind: Kind,
    offset: usize,
    /// Bytes of the whole field, and of one element.
    size: usize,
    each: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Struct(usize),
    Other,
}

#[derive(Debug, Clone)]
struct Struct {
    name: String,
    size: usize,
    fields: Vec<Field>,
    by_name: HashMap<String, usize>,
}

pub struct BlendFile {
    data: Vec<u8>,
    /// 283 for 2.83, 503 for 5.3.
    pub version: u32,
    pointer: usize,
    pub blocks: Vec<Block>,
    /// Data-blocks by address, and other blocks by owner and address
    /// (Blender reuses addresses between data-blocks).
    ids: HashMap<u64, usize>,
    parts: HashMap<(usize, u64), usize>,
    structs: Vec<Struct>,
}

fn bad(text: &str) -> ReadError {
    ReadError(format!("The .blend file is damaged: {text}."))
}

/// The file's bytes without gzip or zstd packing.
fn unpack(raw: Vec<u8>) -> Result<Vec<u8>, ReadError> {
    let mut out = Vec::new();
    if raw.starts_with(&[0x1F, 0x8B]) {
        flate2::read::MultiGzDecoder::new(&raw[..])
            .take(MAX_UNPACKED + 1)
            .read_to_end(&mut out)
            .map_err(|_| bad("it cannot be unpacked"))?;
    } else if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        // One frame per piece, then a skippable frame with a seek table.
        let mut rest = &raw[..];
        while rest.len() >= 8 {
            let magic = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]);
            if magic & 0xFFFF_FFF0 == 0x184D_2A50 {
                let len = u32::from_le_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
                rest = rest.get(8 + len..).unwrap_or_default();
                continue;
            }
            let left = (MAX_UNPACKED + 1).saturating_sub(out.len() as u64);
            ruzstd::decoding::StreamingDecoder::new(&mut rest)
                .map_err(|_| bad("it cannot be unpacked"))?
                .take(left)
                .read_to_end(&mut out)
                .map_err(|_| bad("it cannot be unpacked"))?;
            if out.len() as u64 > MAX_UNPACKED {
                break;
            }
        }
    } else {
        return Ok(raw);
    }
    if out.len() as u64 > MAX_UNPACKED {
        return Err(ReadError("The .blend file is larger than 2 GB unpacked.".into()));
    }
    Ok(out)
}

impl BlendFile {
    pub fn open(raw: Vec<u8>) -> Result<Self, ReadError> {
        let data = unpack(raw)?;
        if !data.starts_with(b"BLENDER") {
            return Err(ReadError("This is not a Blender file.".into()));
        }
        let digits = |range: std::ops::Range<usize>| {
            data.get(range)
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(|t| t.parse::<u32>().ok())
                .ok_or_else(|| bad("its header cannot be read"))
        };
        // "BLENDER-v283", or since 5.0 "BLENDER17-01v0503".
        let (pointer, version, endian, mut at, large) = match data.get(7) {
            Some(b'_') => (4, digits(9..12)?, data[8], 12, false),
            Some(b'-') => (8, digits(9..12)?, data[8], 12, false),
            _ => {
                let (size, format) = (digits(7..9)? as usize, digits(10..12)?);
                if format != 1 || size < 17 {
                    return Err(ReadError(
                        "This .blend file is from a newer Blender than Bhippi can read.".into(),
                    ));
                }
                (8, digits(13..17)?, data[12], size, true)
            }
        };
        match endian {
            b'v' => {}
            b'V' => {
                return Err(ReadError(
                    "This .blend file was saved on an old big-endian computer. Open it in \
                     Blender 2.80 to 4.5 and save it again."
                        .into(),
                ));
            }
            _ => return Err(bad("its header cannot be read")),
        }
        let mut file = Self {
            data,
            version,
            pointer,
            blocks: Vec::new(),
            ids: HashMap::new(),
            parts: HashMap::new(),
            structs: Vec::new(),
        };
        let mut owner = usize::MAX;
        let mut dna = None;
        while let Some((mut block, next)) = file.block_at(at, large) {
            if &block.code == b"ENDB" {
                break;
            }
            let i = file.blocks.len();
            // "OB\0\0": a data-block. Others are four letters or belong to one.
            if block.code[2] == 0 && block.code[3] == 0 {
                owner = i;
                file.ids.entry(block.address).or_insert(i);
            } else if &block.code != b"DATA" {
                owner = usize::MAX;
            }
            if &block.code == b"DNA1" {
                dna = Some(i);
            }
            block.owner = owner;
            file.parts.entry((owner, block.address)).or_insert(i);
            file.blocks.push(block);
            at = next;
        }
        let dna = dna.ok_or_else(|| bad("its catalogue of structures is missing"))?;
        let Block { start, len, .. } = file.blocks[dna];
        file.structs = read_sdna(&file.data[start..start + len], file.pointer)
            .ok_or_else(|| bad("its catalogue of structures cannot be read"))?;
        Ok(file)
    }

    /// The block whose header is at `at`, and where the next one starts.
    fn block_at(&self, at: usize, large: bool) -> Option<(Block, usize)> {
        let u32_at = |o: usize| Some(u32::from_le_bytes(self.data.get(o..o + 4)?.try_into().ok()?));
        let u64_at = |o: usize| Some(u64::from_le_bytes(self.data.get(o..o + 8)?.try_into().ok()?));
        let code: [u8; 4] = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        let (sdna, address, len, count, header) = if large {
            (u32_at(at + 4)?, u64_at(at + 8)?, u64_at(at + 16)?, u64_at(at + 24)?, 32)
        } else if self.pointer == 8 {
            let (len, count) = (u32_at(at + 4)?, u32_at(at + 20)?);
            (u32_at(at + 16)?, u64_at(at + 8)?, len.into(), count.into(), 24)
        } else {
            let (len, count) = (u32_at(at + 4)?, u32_at(at + 16)?);
            (u32_at(at + 12)?, u32_at(at + 8)?.into(), len.into(), count.into(), 20)
        };
        let start = at + header;
        let len = usize::try_from(len).ok()?;
        let next = start.checked_add(len).filter(|n| *n <= self.data.len());
        // A file cut off in its last block still gives the ones before it.
        let next = next.or_else(|| (&code == b"ENDB").then_some(start))?;
        let count = usize::try_from(count).ok()?;
        let len = next - start;
        Some((Block { code, address, sdna: sdna as usize, count, start, len, owner: 0 }, next))
    }

    /// All data-blocks of a kind (`b"OB"`), in file order.
    pub fn ids(&self, code: &[u8; 2]) -> impl Iterator<Item = Item<'_>> {
        let code = [code[0], code[1], 0, 0];
        (0..self.blocks.len())
            .filter(move |i| self.blocks[*i].code == code)
            .filter_map(|i| self.items(i).first())
    }

    /// The first block with this code (`b"GLOB"`).
    pub fn first(&self, code: &[u8; 4]) -> Option<Item<'_>> {
        let i = self.blocks.iter().position(|b| &b.code == code)?;
        self.items(i).first()
    }

    /// The blocks written with a data-block, itself first.
    pub fn owned(&self, id: Item<'_>) -> impl Iterator<Item = Item<'_>> {
        let owner = id.block;
        (owner..self.blocks.len())
            .take_while(move |i| self.blocks[*i].owner == owner)
            .filter_map(|i| self.items(i).first())
    }

    fn items(&self, block: usize) -> Items<'_> {
        let b = &self.blocks[block];
        Items { file: self, block, sdna: b.sdna, bytes: &self.data[b.start..b.start + b.len] }
    }

    fn find(&self, owner: usize, address: u64) -> Option<usize> {
        if address == 0 {
            return None;
        }
        self.parts.get(&(owner, address)).or_else(|| self.ids.get(&address)).copied()
    }

    fn struct_named(&self, name: &str) -> Option<usize> {
        self.structs.iter().position(|s| s.name == name)
    }
}

fn read_sdna(data: &[u8], pointer: usize) -> Option<Vec<Struct>> {
    let mut at = 0usize;
    let tag = |at: &mut usize, want: &[u8; 4]| {
        *at = at.next_multiple_of(4);
        let found = data.get(*at..*at + 4)? == want;
        *at += 4;
        found.then_some(())
    };
    let number = |at: &mut usize| {
        let n = u32::from_le_bytes(data.get(*at..*at + 4)?.try_into().ok()?) as usize;
        *at += 4;
        (n <= MAX_NAMES).then_some(n)
    };
    let short = |at: &mut usize| {
        let n = u16::from_le_bytes(data.get(*at..*at + 2)?.try_into().ok()?);
        *at += 2;
        Some(n as usize)
    };
    let strings = |at: &mut usize, n: usize| {
        (0..n)
            .map(|_| {
                let rest = data.get(*at..)?;
                let end = rest.iter().position(|b| *b == 0)?;
                *at += end + 1;
                Some(String::from_utf8_lossy(&rest[..end]).into_owned())
            })
            .collect::<Option<Vec<_>>>()
    };
    tag(&mut at, b"SDNA")?;
    tag(&mut at, b"NAME")?;
    let n = number(&mut at)?;
    let names = strings(&mut at, n)?;
    tag(&mut at, b"TYPE")?;
    let n = number(&mut at)?;
    let types = strings(&mut at, n)?;
    tag(&mut at, b"TLEN")?;
    let sizes = types.iter().map(|_| short(&mut at)).collect::<Option<Vec<_>>>()?;
    tag(&mut at, b"STRC")?;
    let n = number(&mut at)?;
    let mut raw = Vec::new();
    for _ in 0..n {
        let (ty, count) = (short(&mut at)?, short(&mut at)?);
        let fields = (0..count)
            .map(|_| Some((short(&mut at)?, short(&mut at)?)))
            .collect::<Option<Vec<_>>>()?;
        raw.push((ty, fields));
    }
    let struct_of: HashMap<usize, usize> =
        raw.iter().enumerate().map(|(i, (ty, _))| (*ty, i)).collect();
    raw.iter()
        .map(|(ty, list)| {
            let mut offset = 0usize;
            let mut fields = Vec::with_capacity(list.len());
            let mut by_name = HashMap::new();
            for (ty, name) in list {
                let text = names.get(*name)?;
                // "*next", "mat[4][4]", "(*call)()", "**mat".
                let is_pointer = text.starts_with('*') || text.starts_with("(*");
                let count = text
                    .split('[')
                    .skip(1)
                    .filter_map(|d| d.strip_suffix(']')?.parse::<usize>().ok())
                    .try_fold(1usize, usize::checked_mul)?;
                let plain = text.trim_start_matches(['(', '*']);
                let plain = plain.split(['[', ')']).next().unwrap_or("").to_string();
                let each = if is_pointer { pointer } else { *sizes.get(*ty)? };
                let size = each.checked_mul(count)?;
                let kind = match types.get(*ty)?.as_str() {
                    "char" | "int8_t" => Kind::I8,
                    "uchar" | "uint8_t" | "bool" => Kind::U8,
                    "short" | "int16_t" => Kind::I16,
                    "ushort" | "uint16_t" => Kind::U16,
                    "int" | "int32_t" => Kind::I32,
                    "uint" | "uint32_t" => Kind::U32,
                    // "long" has always been written with its size.
                    "long" | "int64_t" if each == 8 => Kind::I64,
                    "long" => Kind::I32,
                    "ulong" | "uint64_t" if each == 8 => Kind::U64,
                    "ulong" => Kind::U32,
                    "float" => Kind::F32,
                    "double" => Kind::F64,
                    _ => struct_of.get(ty).map_or(Kind::Other, |s| Kind::Struct(*s)),
                };
                by_name.entry(plain.clone()).or_insert(fields.len());
                fields.push(Field { name: plain, pointer: is_pointer, kind, offset, size, each });
                offset = offset.checked_add(size)?;
            }
            Some(Struct { name: types.get(*ty)?.clone(), size: *sizes.get(*ty)?, fields, by_name })
        })
        .collect()
}

/// A block seen as an array of structs.
#[derive(Clone, Copy)]
pub struct Items<'a> {
    file: &'a BlendFile,
    block: usize,
    sdna: usize,
    /// The block from where the pointer points.
    pub bytes: &'a [u8],
}

impl<'a> Items<'a> {
    fn each(&self) -> usize {
        self.file.structs.get(self.sdna).map_or(0, |s| s.size)
    }

    /// How many whole structs are there.
    pub fn len(&self) -> usize {
        self.bytes.len().checked_div(self.each()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> Option<Item<'a>> {
        let size = self.each();
        if size == 0 {
            return None;
        }
        let start = i.checked_mul(size)?;
        let bytes = self.bytes.get(start..start.checked_add(size)?)?;
        Some(Item { file: self.file, block: self.block, sdna: self.sdna, bytes })
    }

    pub fn first(&self) -> Option<Item<'a>> {
        self.get(0)
    }

    pub fn iter(self) -> impl Iterator<Item = Item<'a>> {
        (0..self.len()).map_while(move |i| self.get(i))
    }

    /// The same bytes as structs of another type (for `void *` data whose
    /// block names no type of its own).
    pub fn cast(&self, name: &str) -> Option<Items<'a>> {
        Some(Items { sdna: self.file.struct_named(name)?, ..*self })
    }

    /// The values of a raw block.
    pub fn f32s(&self) -> Vec<f32> {
        self.bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
    }

    pub fn i32s(&self) -> Vec<i32> {
        self.bytes.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect()
    }
}

/// One struct in the file.
#[derive(Clone, Copy)]
pub struct Item<'a> {
    file: &'a BlendFile,
    block: usize,
    sdna: usize,
    bytes: &'a [u8],
}

impl<'a> Item<'a> {
    pub fn type_name(&self) -> &'a str {
        self.file.structs.get(self.sdna).map_or("", |s| &s.name)
    }

    /// The address this struct's block had: names a data-block.
    pub fn address(&self) -> u64 {
        self.file.blocks[self.block].address
    }

    /// Of the Blender that wrote the file (405 for 4.5).
    pub fn version(&self) -> u32 {
        self.file.version
    }

    /// How many structs its block holds.
    pub fn count(&self) -> usize {
        self.file.blocks[self.block].count
    }

    fn field(&self, name: &str) -> Option<(&'a Field, &'a [u8])> {
        let s = self.file.structs.get(self.sdna)?;
        let f = &s.fields[*s.by_name.get(name)?];
        Some((f, self.bytes.get(f.offset..f.offset + f.size)?))
    }

    pub fn has(&self, name: &str) -> bool {
        self.field(name).is_some()
    }

    /// A field's numbers (one, or an array flattened in memory order).
    pub fn numbers(&self, name: &str) -> Vec<f64> {
        let Some((f, bytes)) = self.field(name) else { return Vec::new() };
        if f.pointer || f.each == 0 {
            return Vec::new();
        }
        bytes.chunks_exact(f.each).filter_map(|b| number(f.kind, b)).collect()
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        let (f, bytes) = self.field(name)?;
        if f.pointer {
            return None;
        }
        number(f.kind, bytes.get(..f.each)?)
    }

    pub fn f32(&self, name: &str) -> Option<f32> {
        self.number(name).map(|v| v as f32)
    }

    /// A whole number; 0 when the field is not there.
    pub fn int(&self, name: &str) -> i64 {
        self.number(name).unwrap_or(0.0) as i64
    }

    pub fn f32s<const N: usize>(&self, name: &str) -> Option<[f32; N]> {
        let v = self.numbers(name);
        (v.len() >= N).then(|| std::array::from_fn(|i| v[i] as f32))
    }

    /// Sixteen floats, as Blender stores matrices: one column after another.
    pub fn matrix(&self, name: &str) -> Option<[[f32; 4]; 4]> {
        let v: [f32; 16] = self.f32s(name)?;
        Some(std::array::from_fn(|c| std::array::from_fn(|r| v[c * 4 + r])))
    }

    /// A text field (`char name[66]`), or the text a `char *` points to.
    pub fn text(&self, name: &str) -> String {
        let bytes = match self.field(name) {
            Some((f, _)) if f.pointer => self.follow(name).map_or(&[][..], |i| i.bytes),
            Some((_, bytes)) => bytes,
            None => &[],
        };
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }

    /// A struct inside this one.
    pub fn sub(&self, name: &str) -> Option<Item<'a>> {
        self.subs(name)?.first()
    }

    /// An array of structs inside this one.
    pub fn subs(&self, name: &str) -> Option<Items<'a>> {
        let (f, bytes) = self.field(name)?;
        match f.kind {
            Kind::Struct(sdna) if !f.pointer => {
                Some(Items { file: self.file, block: self.block, sdna, bytes })
            }
            _ => None,
        }
    }

    fn pointer_at(&self, name: &str) -> Option<(&'a Field, u64)> {
        let (f, bytes) = self.field(name)?;
        f.pointer.then(|| Some((f, address(bytes, self.file.pointer)?)))?
    }

    /// The raw address a pointer field holds (0: none).
    pub fn pointer(&self, name: &str) -> u64 {
        self.pointer_at(name).map_or(0, |(_, a)| a)
    }

    /// Whether an array of pointers (`*mtex[18]`) names anything.
    pub fn has_pointers(&self, name: &str) -> bool {
        self.field(name).is_some_and(|(f, bytes)| f.pointer && bytes.iter().any(|b| *b != 0))
    }

    /// What a pointer field points to.
    pub fn follow(&self, name: &str) -> Option<Items<'a>> {
        let (f, to) = self.pointer_at(name)?;
        self.at(to).map(|items| match f.kind {
            // Blocks of old files do not always say what they hold.
            Kind::Struct(s) if self.file.blocks[items.block].sdna == 0 => {
                Items { sdna: s, ..items }
            }
            _ => items,
        })
    }

    fn at(&self, to: u64) -> Option<Items<'a>> {
        let owner = self.file.blocks[self.block].owner;
        Some(self.file.items(self.file.find(owner, to)?))
    }

    /// The structs a field of pointers to pointers (`Material **mat`) lists;
    /// empty slots stay.
    pub fn follow_list(&self, name: &str) -> Vec<Option<Item<'a>>> {
        let Some(list) = self.follow(name) else { return Vec::new() };
        list.bytes
            .chunks_exact(self.file.pointer)
            .map(|b| self.at(address(b, self.file.pointer)?)?.first())
            .collect()
    }

    /// A `ListBase` field: the structs chained by their `next`.
    pub fn list(&self, name: &str) -> Vec<Item<'a>> {
        let mut out = Vec::new();
        let mut next = self.sub(name).and_then(|l| l.follow("first")).and_then(|i| i.first());
        // A damaged chain may loop; no list is longer than the file's blocks.
        while let Some(item) = next {
            if out.len() > self.file.blocks.len() {
                break;
            }
            out.push(item);
            next = item.follow("next").and_then(|i| i.first());
        }
        out
    }

    /// A data-block's name without its two-letter kind.
    pub fn id_name(&self) -> String {
        self.sub("id").map_or(String::new(), |id| id.text("name").chars().skip(2).collect())
    }

    /// The fields' names, for looking into a file by hand.
    pub fn fields(&self) -> Vec<(String, String)> {
        let Some(s) = self.file.structs.get(self.sdna) else { return Vec::new() };
        s.fields
            .iter()
            .map(|f| {
                let value = match f.kind {
                    _ if f.pointer => format!("-> {:x}", self.pointer(&f.name)),
                    Kind::Struct(i) => format!("{{{}}}", self.file.structs[i].name),
                    Kind::I8 if f.size > 1 => format!("{:?}", self.text(&f.name)),
                    _ => format!("{:?}", self.numbers(&f.name)),
                };
                (f.name.clone(), value)
            })
            .collect()
    }
}

fn address(bytes: &[u8], pointer: usize) -> Option<u64> {
    if pointer == 4 {
        Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?).into())
    } else {
        Some(u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?))
    }
}

fn number(kind: Kind, b: &[u8]) -> Option<f64> {
    Some(match kind {
        Kind::I8 => f64::from(*b.first()? as i8),
        Kind::U8 => f64::from(*b.first()?),
        Kind::I16 => i16::from_le_bytes(b.try_into().ok()?).into(),
        Kind::U16 => u16::from_le_bytes(b.try_into().ok()?).into(),
        Kind::I32 => i32::from_le_bytes(b.try_into().ok()?).into(),
        Kind::U32 => u32::from_le_bytes(b.try_into().ok()?).into(),
        Kind::I64 => i64::from_le_bytes(b.try_into().ok()?) as f64,
        Kind::U64 => u64::from_le_bytes(b.try_into().ok()?) as f64,
        Kind::F32 => f32::from_le_bytes(b.try_into().ok()?).into(),
        Kind::F64 => f64::from_le_bytes(b.try_into().ok()?),
        Kind::Struct(_) | Kind::Other => return None,
    })
}
