//! Unpacks the numbers of glTF files made small for the web
//! (`EXT_meshopt_compression`): points, triangles and lists of indices, and
//! the filters that lie over them. Written after the extension's description;
//! a broken file gives an error, never a wrong read.

/// What a packed piece of a buffer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Attributes,
    Triangles,
    Indices,
}

/// What still lies over the numbers when they are unpacked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    None,
    /// Directions folded onto a square.
    Octahedral,
    /// Turns without their largest number.
    Quaternion,
    /// 24 bits and an exponent of 8.
    Exponential,
}

/// Points come in groups of so many.
const GROUP: usize = 16;

/// The bytes of a packed piece: `count` elements of `stride` bytes each.
pub(crate) fn unpack(
    packed: &[u8],
    (count, stride): (usize, usize),
    mode: Mode,
    filter: Filter,
) -> Result<Vec<u8>, String> {
    if count.checked_mul(stride).is_none_or(|n| n > 1 << 30) {
        return Err("more numbers than a model has".into());
    }
    let short = "a packed piece ends too soon";
    let mut out = match mode {
        Mode::Attributes if stride % 4 == 0 && (4..=256).contains(&stride) => {
            attributes(packed, count, stride).ok_or(short)?
        }
        Mode::Triangles if count.is_multiple_of(3) => {
            as_bytes(&triangles(packed, count).ok_or(short)?, stride)?
        }
        Mode::Indices => as_bytes(&indices(packed, count).ok_or(short)?, stride)?,
        _ => return Err(format!("{mode:?} of {stride} bytes")),
    };
    match filter {
        Filter::None => {}
        Filter::Octahedral if stride == 4 => out.as_chunks_mut::<4>().0.iter_mut().for_each(|e| {
            let v = [e[0], e[1], e[2]].map(|b| f32::from(b as i8));
            for (to, v) in e.iter_mut().zip(direction(v, 127.0)) {
                *to = v as i8 as u8;
            }
        }),
        Filter::Octahedral if stride == 8 => out.as_chunks_mut::<8>().0.iter_mut().for_each(|e| {
            let v = [0, 2, 4].map(|k| f32::from(short_at(e, k)));
            for (to, v) in e.as_chunks_mut::<2>().0.iter_mut().zip(direction(v, 32767.0)) {
                to.copy_from_slice(&(v as i16).to_le_bytes());
            }
        }),
        Filter::Quaternion if stride == 8 => {
            out.as_chunks_mut::<8>().0.iter_mut().for_each(|e| turn(e));
        }
        Filter::Exponential => out.as_chunks_mut::<4>().0.iter_mut().for_each(|e| {
            let v = i32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let v = ((v << 8) >> 8) as f32 * f32::from_bits((((v >> 24) + 127) as u32) << 23);
            e.copy_from_slice(&v.to_le_bytes());
        }),
        _ => return Err(format!("{filter:?} over {stride} bytes")),
    }
    Ok(out)
}

fn as_bytes(all: &[u32], size: usize) -> Result<Vec<u8>, String> {
    match size {
        2 => Ok(all.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect()),
        4 => Ok(all.iter().flat_map(|i| i.to_le_bytes()).collect()),
        _ => Err(format!("indices of {size} bytes")),
    }
}

/// The next `n` bytes.
fn take<'a>(from: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (taken, rest) = from.split_at_checked(n)?;
    *from = rest;
    Some(taken)
}

/// Sixteen differences of one byte: none at all, two or four bits each (the
/// largest number says that a whole byte follows), or whole bytes.
fn group(from: &mut &[u8], bits: u8) -> Option<[u8; GROUP]> {
    let mut out = [0; GROUP];
    let width = match bits {
        0 => return Some(out),
        3 => return take(from, GROUP)?.try_into().ok(),
        bits => usize::from(bits) * 2,
    };
    let (packed, most) = (take(from, GROUP * width / 8)?, (1u8 << width) - 1);
    for (i, o) in out.iter_mut().enumerate() {
        let at = i * width;
        *o = (packed[at / 8] >> (8 - width - at % 8)) & most;
        if *o == most {
            *o = take(from, 1)?[0];
        }
    }
    Some(out)
}

fn attributes(packed: &[u8], count: usize, stride: usize) -> Option<Vec<u8>> {
    let mut from = packed.strip_prefix(&[0xa0])?;
    // What the first differences start from stands at the end.
    let end = from.len().checked_sub(stride)?;
    let mut last = from[end..].to_vec();
    let block = ((8192 / stride) & !(GROUP - 1)).min(256);
    let mut out = vec![0; count * stride];
    for part in out.chunks_mut(block * stride) {
        let many = part.len() / stride;
        let groups = many.div_ceil(GROUP);
        for (k, last) in last.iter_mut().enumerate() {
            let widths = take(&mut from, groups.div_ceil(4))?;
            for g in 0..groups {
                let differences = group(&mut from, (widths[g / 4] >> (g % 4 * 2)) & 3)?;
                for (i, d) in differences.into_iter().enumerate().take(many - g * GROUP) {
                    *last = last.wrapping_add((d >> 1) ^ (d & 1).wrapping_neg());
                    part[(g * GROUP + i) * stride + k] = *last;
                }
            }
        }
    }
    (from.len() == stride.max(32)).then_some(out)
}

/// A number of up to 32 bits, seven in a byte.
fn number(from: &mut &[u8]) -> Option<u32> {
    let mut out = 0;
    for shift in [0, 7, 14, 21, 28] {
        let byte = take(from, 1)?[0];
        out |= u32::from(byte & 127) << shift;
        if byte < 128 {
            break;
        }
    }
    Some(out)
}

fn difference(v: u32) -> u32 {
    (v >> 1) ^ (v & 1).wrapping_neg()
}

/// What was used last, sixteen of them.
struct Lately<T>([T; 16], usize);

impl<T: Copy> Lately<T> {
    fn push(&mut self, v: T) {
        self.0[self.1] = v;
        self.1 = (self.1 + 1) & 15;
    }

    /// The `n`th before the next one.
    fn back(&self, n: u8) -> T {
        self.0[self.1.wrapping_sub(usize::from(n)) & 15]
    }
}

fn triangles(packed: &[u8], count: usize) -> Option<Vec<u32>> {
    let mut codes = match packed.split_first()? {
        (0xe0 | 0xe1, rest) => rest,
        _ => return None,
    };
    let ones = if packed[0] == 0xe1 { 13 } else { 15 };
    let codes = (take(&mut codes, count / 3)?, codes);
    let (codes, mut data) = codes;
    let (rest, table) = data.split_at_checked(data.len().checked_sub(16)?)?;
    data = rest;
    let mut edges = Lately([[u32::MAX; 2]; 16], 0);
    let mut points = Lately([u32::MAX; 16], 0);
    let (mut next, mut last) = (0u32, 0u32);
    let mut out = Vec::with_capacity(count);
    let new = |next: &mut u32| {
        *next = next.wrapping_add(1);
        next.wrapping_sub(1)
    };
    for code in codes {
        let (high, low) = (code >> 4, code & 15);
        if high < 15 {
            // On an edge that was used lately.
            let [a, b] = edges.back(high + 1);
            let c = if low == 0 {
                new(&mut next)
            } else if low < ones {
                points.back(low + 1)
            } else {
                let by = match low {
                    15 => difference(number(&mut data)?),
                    13 => u32::MAX,
                    _ => 1,
                };
                last = last.wrapping_add(by);
                last
            };
            if low == 0 || low >= ones {
                points.push(c);
            }
            edges.push([c, b]);
            edges.push([a, c]);
            out.extend([a, b, c]);
            continue;
        }
        let more = if low < 14 { table[usize::from(low)] } else { take(&mut data, 1)?[0] };
        if low >= 14 && more == 0 {
            next = 0;
        }
        let (fb, fc) = (more >> 4, more & 15);
        // The new points are counted before any index is read.
        let mut corner = |f: u8| if f == 0 { new(&mut next) } else { points.back(f) };
        let mut abc = [if low == 15 { 0 } else { corner(0) }, corner(fb), corner(fc)];
        let free = [low == 15, low >= 14 && fb == 15, low >= 14 && fc == 15];
        for (v, free) in abc.iter_mut().zip(free) {
            if free {
                last = last.wrapping_add(difference(number(&mut data)?));
                *v = last;
            }
        }
        let [a, b, c] = abc;
        points.push(a);
        for (v, f, free) in [(b, fb, free[1]), (c, fc, free[2])] {
            if f == 0 || free {
                points.push(v);
            }
        }
        edges.push([b, a]);
        edges.push([c, b]);
        edges.push([a, c]);
        out.extend(abc);
    }
    data.is_empty().then_some(out)
}

fn indices(packed: &[u8], count: usize) -> Option<Vec<u32>> {
    let (0xd0 | 0xd1, rest) = packed.split_first()? else { return None };
    let mut data = rest.get(..rest.len().checked_sub(4)?)?;
    let mut last = [0u32; 2];
    // Each takes a byte or more, whatever the file says.
    let mut out = Vec::with_capacity(count.min(data.len()));
    for _ in 0..count {
        let v = number(&mut data)?;
        let last = &mut last[(v & 1) as usize];
        *last = last.wrapping_add(difference(v >> 1));
        out.push(*last);
    }
    data.is_empty().then_some(out)
}

fn short_at(e: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([e[at], e[at + 1]])
}

/// A half goes to the even number, as in meshoptimizer's own unpacker.
fn rounded(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// A direction of the length `most` from its place on the folded square.
fn direction([x, y, one]: [f32; 3], most: f32) -> [i32; 3] {
    let z = one - x.abs() - y.abs();
    let t = z.min(0.0);
    let x = x + if x >= 0.0 { t } else { -t };
    let y = y + if y >= 0.0 { t } else { -t };
    let s = most / (x * x + y * y + z * z).sqrt();
    [x, y, z].map(|v| rounded(v * s))
}

/// A turn from its three smaller numbers.
fn turn(e: &mut [u8]) {
    let w = short_at(e, 6);
    let s = std::f32::consts::FRAC_1_SQRT_2 / f32::from(w | 3);
    let v = [0, 2, 4].map(|k| f32::from(short_at(e, k)) * s);
    let left = (1.0 - v.iter().map(|v| v * v).sum::<f32>()).max(0.0).sqrt();
    for (k, v) in [left, v[0], v[1], v[2]].into_iter().enumerate() {
        let at = (((w & 3) as usize + k) & 3) * 2;
        e[at..at + 2].copy_from_slice(&(rounded(v * 32767.0) as i16).to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn bytes(hex: &str) -> Vec<u8> {
        let two = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        (0..hex.len()).step_by(2).map(two).collect()
    }

    /// FNV-1a.
    fn sum(of: &[u8]) -> u64 {
        let next = |h: u64, b: &u8| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        of.iter().fold(0xcbf2_9ce4_8422_2325, next)
    }

    /// A few bytes that say they are more than any memory holds.
    #[test]
    fn a_false_count_reserves_nothing() {
        let most = (1usize << 40, 0);
        assert!(unpack(&[0xd0, 0, 0, 0, 0], most, Mode::Indices, Filter::None).is_err());
        assert!(unpack(&[0xe1; 20], most, Mode::Triangles, Filter::None).is_err());
    }

    /// Packed by meshoptimizer itself, with the sum of what its own unpacker
    /// makes of it.
    #[test]
    fn it_unpacks_what_meshoptimizer_packs() {
        let all: Vec<Value> =
            serde_json::from_str(include_str!("../tests/data/meshopt.json")).unwrap();
        assert_eq!(all.len(), 10);
        for one in all {
            let (name, text) = (one["name"].as_str().unwrap(), |k: &str| one[k].as_str().unwrap());
            let mode = match text("mode") {
                "ATTRIBUTES" => Mode::Attributes,
                "TRIANGLES" => Mode::Triangles,
                _ => Mode::Indices,
            };
            let filter = match text("filter") {
                "NONE" => Filter::None,
                "OCTAHEDRAL" => Filter::Octahedral,
                "QUATERNION" => Filter::Quaternion,
                _ => Filter::Exponential,
            };
            let number = |k: &str| one[k].as_u64().unwrap() as usize;
            let (size, packed) = ((number("count"), number("stride")), bytes(text("packed")));
            let plain =
                unpack(&packed, size, mode, filter).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(plain.len(), size.0 * size.1, "{name}");
            assert_eq!(format!("{:x}", sum(&plain)), text("sum"), "{name}");
            // Broken ones give an error or other numbers, and nothing worse.
            for cut in [0, 1, packed.len() / 2, packed.len() - 1] {
                assert!(unpack(&packed[..cut], size, mode, filter).is_err(), "{name} cut at {cut}");
            }
            for i in 0..packed.len().min(200) {
                let mut other = packed.clone();
                other[i] ^= 0x5a;
                let _ = unpack(&other, size, mode, filter);
            }
        }
        assert!(unpack(&[], (usize::MAX, 2), Mode::Indices, Filter::None).is_err());
    }
}
