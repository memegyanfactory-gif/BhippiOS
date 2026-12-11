//! GPU texel formats shared by DDS, KTX and KTX2: uncompressed and packed
//! integer formats (by their bit masks), half and float formats, and the
//! block-compressed ones (BC1–BC7, ETC1/ETC2/EAC, ASTC) through the
//! `texture2ddecoder` crate. Signed BC4/BC5 are decoded here (the crate has
//! only the unsigned forms).

use super::{PictureError, Pixels, Surface, damaged, unsupported};

/// How one texel (or one block of texels) is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Texel {
    /// A packed integer pixel of `bytes` bytes (little-endian), each
    /// channel found by its mask (0: absent). Covers RGBA8, BGRA8, RGB8,
    /// 565, 1555, 4444, 10:10:10:2, L8, A8, L8A8 and the like.
    Masked {
        bytes: u8,
        r: u32,
        g: u32,
        b: u32,
        a: u32,
        luminance: bool,
    },
    /// 16-bit unsigned integers per channel (1–4 channels).
    U16 {
        channels: u8,
    },
    /// Half floats per channel.
    F16 {
        channels: u8,
    },
    /// 32-bit floats per channel.
    F32 {
        channels: u8,
    },
    /// R11G11B10 unsigned floats.
    R11G11B10F,
    /// RGB9E5 shared exponent.
    Rgb9E5,
    Bc1,
    Bc2,
    Bc3,
    Bc4 {
        signed: bool,
    },
    Bc5 {
        signed: bool,
    },
    Bc6h {
        signed: bool,
    },
    Bc7,
    Etc1,
    Etc2Rgb,
    Etc2Rgba1,
    Etc2Rgba8,
    EacR11 {
        signed: bool,
    },
    EacRg11 {
        signed: bool,
    },
    Astc {
        w: u8,
        h: u8,
    },
}

impl Texel {
    pub const RGBA8: Texel = Texel::Masked {
        bytes: 4,
        r: 0xff,
        g: 0xff00,
        b: 0xff_0000,
        a: 0xff00_0000,
        luminance: false,
    };
    pub const BGRA8: Texel = Texel::Masked {
        bytes: 4,
        r: 0xff_0000,
        g: 0xff00,
        b: 0xff,
        a: 0xff00_0000,
        luminance: false,
    };
    pub const BGRX8: Texel =
        Texel::Masked { bytes: 4, r: 0xff_0000, g: 0xff00, b: 0xff, a: 0, luminance: false };
    pub const RGB8: Texel =
        Texel::Masked { bytes: 3, r: 0xff, g: 0xff00, b: 0xff_0000, a: 0, luminance: false };
    pub const BGR8: Texel =
        Texel::Masked { bytes: 3, r: 0xff_0000, g: 0xff00, b: 0xff, a: 0, luminance: false };
    pub const R8: Texel = Texel::Masked { bytes: 1, r: 0xff, g: 0, b: 0, a: 0, luminance: false };
    pub const RG8: Texel =
        Texel::Masked { bytes: 2, r: 0xff, g: 0xff00, b: 0, a: 0, luminance: false };
    pub const L8: Texel = Texel::Masked { bytes: 1, r: 0xff, g: 0, b: 0, a: 0, luminance: true };
    pub const LA8: Texel =
        Texel::Masked { bytes: 2, r: 0xff, g: 0, b: 0, a: 0xff00, luminance: true };
    pub const A8: Texel = Texel::Masked { bytes: 1, r: 0, g: 0, b: 0, a: 0xff, luminance: false };

    /// Packed 16-bit formats by masks.
    pub const fn masked16(r: u32, g: u32, b: u32, a: u32) -> Texel {
        Texel::Masked { bytes: 2, r, g, b, a, luminance: false }
    }

    pub const fn masked32(r: u32, g: u32, b: u32, a: u32) -> Texel {
        Texel::Masked { bytes: 4, r, g, b, a, luminance: false }
    }

    /// (block width, block height, bytes per block); 1×1 for pixels.
    pub fn block(self) -> (u32, u32, u32) {
        match self {
            Self::Masked { bytes, .. } => (1, 1, u32::from(bytes)),
            Self::U16 { channels } | Self::F16 { channels } => (1, 1, 2 * u32::from(channels)),
            Self::F32 { channels } => (1, 1, 4 * u32::from(channels)),
            Self::R11G11B10F | Self::Rgb9E5 => (1, 1, 4),
            Self::Bc1 | Self::Bc4 { .. } | Self::Etc1 | Self::Etc2Rgb | Self::Etc2Rgba1 => {
                (4, 4, 8)
            }
            Self::EacR11 { .. } => (4, 4, 8),
            Self::Bc2
            | Self::Bc3
            | Self::Bc5 { .. }
            | Self::Bc6h { .. }
            | Self::Bc7
            | Self::Etc2Rgba8
            | Self::EacRg11 { .. } => (4, 4, 16),
            Self::Astc { w, h } => (u32::from(w), u32::from(h), 16),
        }
    }

    /// Bytes one `w × h` image takes (with `row_align` padding per row of
    /// uncompressed pixels, as KTX 1 has).
    pub fn image_size(self, w: u32, h: u32, row_align: u32) -> usize {
        let (bw, bh, bytes) = self.block();
        let row = u64::from(w.div_ceil(bw)) * u64::from(bytes);
        let row = if bw == 1 && row_align > 1 {
            row.div_ceil(u64::from(row_align)) * u64::from(row_align)
        } else {
            row
        };
        // Saturating: a damaged header's huge sides give a size no file has,
        // which the callers then report as cut short.
        usize::try_from(row.saturating_mul(u64::from(h.div_ceil(bh)))).unwrap_or(usize::MAX)
    }

    /// Floats (HDR) or display values.
    pub fn is_hdr(self) -> bool {
        matches!(
            self,
            Self::F16 { .. }
                | Self::F32 { .. }
                | Self::R11G11B10F
                | Self::Rgb9E5
                | Self::Bc6h { .. }
        )
    }

    pub fn has_alpha(self) -> bool {
        match self {
            Self::Masked { a, .. } => a != 0,
            Self::U16 { channels } | Self::F16 { channels } | Self::F32 { channels } => {
                channels == 4
            }
            Self::Bc1 | Self::Bc2 | Self::Bc3 | Self::Bc7 | Self::Etc2Rgba1 | Self::Etc2Rgba8 => {
                true
            }
            Self::Astc { .. } => true,
            _ => false,
        }
    }

    /// The name shown ("BC7", "RGBA 8-bit").
    pub fn name(self) -> String {
        match self {
            Self::Masked { r, g, b, a, luminance, .. } => {
                // Channels in memory order, lowest bits first (DXGI naming).
                let mut order: Vec<(u32, String)> = Vec::new();
                let names: [(&str, u32); 4] = if luminance {
                    [("L", r), ("", 0), ("", 0), ("A", a)]
                } else {
                    [("R", r), ("G", g), ("B", b), ("A", a)]
                };
                for (c, m) in names {
                    if m != 0 {
                        order.push((m.trailing_zeros(), format!("{c}{}", m.count_ones())));
                    }
                }
                order.sort();
                order.into_iter().map(|(_, s)| s).collect()
            }
            Self::U16 { channels } => format!("{} 16-bit", channel_names(channels)),
            Self::F16 { channels } => format!("{} half float", channel_names(channels)),
            Self::F32 { channels } => format!("{} float", channel_names(channels)),
            Self::R11G11B10F => "R11G11B10 float".into(),
            Self::Rgb9E5 => "RGB9E5 shared exponent".into(),
            Self::Bc1 => "BC1 (DXT1)".into(),
            Self::Bc2 => "BC2 (DXT3)".into(),
            Self::Bc3 => "BC3 (DXT5)".into(),
            Self::Bc4 { signed } => format!("BC4{}", if signed { " signed" } else { "" }),
            Self::Bc5 { signed } => format!("BC5{}", if signed { " signed" } else { "" }),
            Self::Bc6h { signed } => format!("BC6H {}", if signed { "signed" } else { "unsigned" }),
            Self::Bc7 => "BC7".into(),
            Self::Etc1 => "ETC1".into(),
            Self::Etc2Rgb => "ETC2 RGB".into(),
            Self::Etc2Rgba1 => "ETC2 RGB + 1-bit alpha".into(),
            Self::Etc2Rgba8 => "ETC2 RGBA (EAC alpha)".into(),
            Self::EacR11 { signed } => format!("EAC R11{}", if signed { " signed" } else { "" }),
            Self::EacRg11 { signed } => format!("EAC RG11{}", if signed { " signed" } else { "" }),
            Self::Astc { w, h } => format!("ASTC {w}\u{00d7}{h}"),
        }
    }

    pub fn bit_depth(self) -> String {
        match self {
            Self::F16 { .. } => "16-bit half float".into(),
            Self::F32 { .. } => "32-bit float".into(),
            Self::R11G11B10F => "11/11/10-bit float".into(),
            Self::Rgb9E5 => "9-bit + shared exponent".into(),
            Self::Bc6h { .. } => "16-bit half float (compressed)".into(),
            Self::U16 { .. } => "16-bit".into(),
            Self::EacR11 { .. } | Self::EacRg11 { .. } => "11-bit (compressed)".into(),
            Self::Masked { r, g, b, a, .. } => {
                let max = [r, g, b, a].iter().map(|m| m.count_ones()).max().unwrap_or(8);
                format!("{max}-bit")
            }
            _ => "8-bit (compressed)".into(),
        }
    }

    pub fn channels(self) -> &'static str {
        match self {
            Self::Masked { luminance: true, a, .. } => {
                if a != 0 {
                    "Grey + alpha"
                } else {
                    "Grey"
                }
            }
            Self::Masked { r, g, b, a, .. } => match (r != 0, g != 0, b != 0, a != 0) {
                (false, false, false, true) => "Alpha",
                (true, false, false, false) => "R",
                (true, true, false, false) => "RG",
                (_, _, _, true) => "RGBA",
                _ => "RGB",
            },
            Self::U16 { channels } | Self::F16 { channels } | Self::F32 { channels } => {
                channel_names(channels)
            }
            Self::Bc4 { .. } | Self::EacR11 { .. } => "R",
            Self::Bc5 { .. } | Self::EacRg11 { .. } => "RG",
            _ if self.has_alpha() => "RGBA",
            _ => "RGB",
        }
    }
}

fn channel_names(n: u8) -> &'static str {
    match n {
        1 => "R",
        2 => "RG",
        3 => "RGB",
        _ => "RGBA",
    }
}

fn masked_channel(v: u32, mask: u32) -> f32 {
    if mask == 0 {
        return 0.0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    ((v & mask) >> shift) as f32 / max as f32
}

/// R11G11B10's small floats (no sign bit).
fn small_float(bits: u32, mantissa_bits: u32) -> f32 {
    let exp = bits >> mantissa_bits;
    let man = bits & ((1 << mantissa_bits) - 1);
    let m = man as f32 / (1u32 << mantissa_bits) as f32;
    match exp {
        0 => m * 2f32.powi(-14),
        31 => {
            if man == 0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        e => (1.0 + m) * 2f32.powi(e as i32 - 15),
    }
}

fn read_u(d: &[u8], bytes: usize) -> u32 {
    let mut v = 0u32;
    for (i, b) in d.iter().take(bytes).enumerate() {
        v |= u32::from(*b) << (8 * i);
    }
    v
}

/// Decodes one `w × h` image stored as `texel`. `row_align` pads the rows
/// of uncompressed data (KTX 1: 4).
pub(super) fn decode(
    texel: Texel,
    data: &[u8],
    w: u32,
    h: u32,
    row_align: u32,
) -> Result<Surface, PictureError> {
    let need = texel.image_size(w, h, row_align);
    if data.len() < need {
        return Err(damaged(format!(
            "the image data is cut short ({} of {need} bytes)",
            data.len()
        )));
    }
    let (wu, hu) = (w as usize, h as usize);
    let n = wu * hu;
    let (_, _, bpp) = texel.block();
    let row_bytes = |w: usize| {
        let row = w * bpp as usize;
        if row_align > 1 { row.div_ceil(row_align as usize) * row_align as usize } else { row }
    };
    let pixels = match texel {
        Texel::Masked { bytes, r, g, b, a, luminance } => {
            let stride = row_bytes(wu);
            let mut out = vec![0u8; n * 4];
            for y in 0..hu {
                for x in 0..wu {
                    let at = y * stride + x * bytes as usize;
                    let v = read_u(&data[at..], bytes as usize);
                    let cr = masked_channel(v, r);
                    let (cg, cb) = if luminance {
                        (cr, cr)
                    } else {
                        (masked_channel(v, g), masked_channel(v, b))
                    };
                    let ca = if a == 0 { 1.0 } else { masked_channel(v, a) };
                    // Alpha-only: white with its alpha, so it reads on the checkerboard.
                    let (cr, cg, cb) = if r == 0 && g == 0 && b == 0 && a != 0 {
                        (1.0, 1.0, 1.0)
                    } else {
                        (cr, cg, cb)
                    };
                    let o = (y * wu + x) * 4;
                    for (i, c) in [cr, cg, cb, ca].into_iter().enumerate() {
                        out[o + i] = (c * 255.0 + 0.5) as u8;
                    }
                }
            }
            Pixels::Rgba8(out)
        }
        Texel::U16 { channels } => {
            let stride = row_bytes(wu);
            let mut out = vec![0u16; n * 4];
            let c = channels as usize;
            for y in 0..hu {
                for x in 0..wu {
                    let at = y * stride + x * 2 * c;
                    let o = (y * wu + x) * 4;
                    for i in 0..4 {
                        out[o + i] = if i < c {
                            u16::from_le_bytes([data[at + 2 * i], data[at + 2 * i + 1]])
                        } else if i == 3 {
                            u16::MAX
                        } else {
                            0
                        };
                    }
                }
            }
            Pixels::Rgba16(out)
        }
        Texel::F16 { channels } | Texel::F32 { channels } => {
            let half = matches!(texel, Texel::F16 { .. });
            let size = if half { 2 } else { 4 };
            let stride = row_bytes(wu);
            let c = channels as usize;
            let mut out = vec![0f32; n * 4];
            for y in 0..hu {
                for x in 0..wu {
                    let at = y * stride + x * size * c;
                    let o = (y * wu + x) * 4;
                    for i in 0..4 {
                        out[o + i] = if i < c {
                            let p = at + size * i;
                            if half {
                                half::f16::from_le_bytes([data[p], data[p + 1]]).to_f32()
                            } else {
                                f32::from_le_bytes(data[p..p + 4].try_into().expect("4"))
                            }
                        } else if i == 3 {
                            1.0
                        } else if c == 1 {
                            // One channel: grey.
                            out[o]
                        } else {
                            0.0
                        };
                    }
                }
            }
            Pixels::RgbaF32(out)
        }
        Texel::R11G11B10F | Texel::Rgb9E5 => {
            let mut out = vec![0f32; n * 4];
            for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let v = u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().expect("4"));
                let rgb = if texel == Texel::R11G11B10F {
                    [
                        small_float(v & 0x7ff, 6),
                        small_float((v >> 11) & 0x7ff, 6),
                        small_float(v >> 22, 5),
                    ]
                } else {
                    let e = (v >> 27) as i32 - 15 - 9;
                    let s = 2f32.powi(e);
                    [
                        (v & 0x1ff) as f32 * s,
                        ((v >> 9) & 0x1ff) as f32 * s,
                        ((v >> 18) & 0x1ff) as f32 * s,
                    ]
                };
                px.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 1.0]);
            }
            Pixels::RgbaF32(out)
        }
        Texel::Bc4 { signed } | Texel::Bc5 { signed } => {
            Pixels::Rgba8(decode_bc45(texel, data, wu, hu, signed))
        }
        Texel::Bc6h { signed } => Pixels::RgbaF32(super::bc6h::decode(data, wu, hu, signed)),
        block => {
            let mut buf = vec![0u32; n];
            let r = match block {
                Texel::Bc1 => texture2ddecoder::decode_bc1a(data, wu, hu, &mut buf),
                Texel::Bc2 => texture2ddecoder::decode_bc2(data, wu, hu, &mut buf),
                Texel::Bc3 => texture2ddecoder::decode_bc3(data, wu, hu, &mut buf),
                Texel::Bc7 => texture2ddecoder::decode_bc7(data, wu, hu, &mut buf),
                Texel::Etc1 => texture2ddecoder::decode_etc1(data, wu, hu, &mut buf),
                Texel::Etc2Rgb => texture2ddecoder::decode_etc2_rgb(data, wu, hu, &mut buf),
                Texel::Etc2Rgba1 => texture2ddecoder::decode_etc2_rgba1(data, wu, hu, &mut buf),
                Texel::Etc2Rgba8 => texture2ddecoder::decode_etc2_rgba8(data, wu, hu, &mut buf),
                Texel::EacR11 { signed: false } => {
                    texture2ddecoder::decode_eacr(data, wu, hu, &mut buf)
                }
                Texel::EacR11 { signed: true } => {
                    texture2ddecoder::decode_eacr_signed(data, wu, hu, &mut buf)
                }
                Texel::EacRg11 { signed: false } => {
                    texture2ddecoder::decode_eacrg(data, wu, hu, &mut buf)
                }
                Texel::EacRg11 { signed: true } => {
                    return Err(unsupported("signed EAC RG11"));
                }
                Texel::Astc { w: bw, h: bh } => {
                    texture2ddecoder::decode_astc(data, wu, hu, bw as usize, bh as usize, &mut buf)
                }
                _ => unreachable!("handled above"),
            };
            r.map_err(damaged)?;
            // The crate writes BGRA in a little-endian u32.
            let mut out = vec![0u8; n * 4];
            for (o, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(&buf) {
                let [b, g, r, a] = v.to_le_bytes();
                o.copy_from_slice(&[r, g, b, a]);
            }
            Pixels::Rgba8(out)
        }
    };
    Ok(Surface { width: w, height: h, pixels })
}

/// BC4 (R) and BC5 (RG), unsigned or signed (signed values −1…1 shown as
/// 0…1, the way normal maps read).
fn decode_bc45(texel: Texel, data: &[u8], w: usize, h: usize, signed: bool) -> Vec<u8> {
    let two = matches!(texel, Texel::Bc5 { .. });
    let block_bytes = if two { 16 } else { 8 };
    let (bx, by) = (w.div_ceil(4), h.div_ceil(4));
    let mut out = vec![0u8; w * h * 4];
    for j in 0..by {
        for i in 0..bx {
            let at = (j * bx + i) * block_bytes;
            let red = bc4_block(&data[at..at + 8], signed);
            let green = if two { bc4_block(&data[at + 8..at + 16], signed) } else { red };
            for py in 0..4 {
                for px in 0..4 {
                    let (x, y) = (i * 4 + px, j * 4 + py);
                    if x >= w || y >= h {
                        continue;
                    }
                    let k = py * 4 + px;
                    let to8 =
                        |v: f32| ((if signed { v * 0.5 + 0.5 } else { v }) * 255.0 + 0.5) as u8;
                    let o = (y * w + x) * 4;
                    let r = to8(red[k]);
                    let (g, b) = if two { (to8(green[k]), 0) } else { (r, r) };
                    out[o..o + 4].copy_from_slice(&[r, g, b, 255]);
                }
            }
        }
    }
    out
}

/// One BC4 block: 16 values (0…1, or −1…1 signed).
fn bc4_block(b: &[u8], signed: bool) -> [f32; 16] {
    let (e0, e1) = if signed {
        ((b[0] as i8).max(-127) as f32 / 127.0, (b[1] as i8).max(-127) as f32 / 127.0)
    } else {
        (f32::from(b[0]) / 255.0, f32::from(b[1]) / 255.0)
    };
    let greater = if signed { (b[0] as i8) > (b[1] as i8) } else { b[0] > b[1] };
    let mut palette = [0f32; 8];
    palette[0] = e0;
    palette[1] = e1;
    if greater {
        for (k, p) in palette.iter_mut().enumerate().skip(2) {
            let t = (k - 1) as f32;
            *p = ((7.0 - t) * e0 + t * e1) / 7.0;
        }
    } else {
        for (k, p) in palette.iter_mut().enumerate().take(6).skip(2) {
            let t = (k - 1) as f32;
            *p = ((5.0 - t) * e0 + t * e1) / 5.0;
        }
        palette[6] = if signed { -1.0 } else { 0.0 };
        palette[7] = 1.0;
    }
    let mut bits = 0u64;
    for (k, byte) in b[2..8].iter().enumerate() {
        bits |= u64::from(*byte) << (8 * k);
    }
    std::array::from_fn(|k| palette[((bits >> (3 * k)) & 7) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_formats_by_mask() {
        // 565: pure red, pure green.
        let t = Texel::masked16(0xf800, 0x07e0, 0x001f, 0);
        let s = decode(t, &[0x00, 0xf8, 0xe0, 0x07], 2, 1, 1).unwrap();
        assert_eq!(s.pixels, Pixels::Rgba8(vec![255, 0, 0, 255, 0, 255, 0, 255]));
        assert_eq!(t.name(), "B5G6R5");
        assert_eq!(Texel::RGBA8.name(), "R8G8B8A8");
        let s = decode(Texel::BGRA8, &[1, 2, 3, 4], 1, 1, 1).unwrap();
        assert_eq!(s.pixels, Pixels::Rgba8(vec![3, 2, 1, 4]));
    }

    #[test]
    fn floats_and_shared_exponents() {
        let one = half::f16::from_f32(2.5).to_le_bytes();
        let s = decode(Texel::F16 { channels: 1 }, &one, 1, 1, 1).unwrap();
        assert_eq!(s.pixels, Pixels::RgbaF32(vec![2.5, 2.5, 2.5, 1.0]));
        // RGB9E5: mantissa 256 with exponent 16 is 256 × 2^(16−24) = 1.0.
        let v: u32 = 256 | (16 << 27);
        let s = decode(Texel::Rgb9E5, &v.to_le_bytes(), 1, 1, 1).unwrap();
        assert_eq!(s.texel(0, 0)[0], 1.0);
    }

    #[test]
    fn short_data_is_damage() {
        let e = decode(Texel::Bc7, &[0; 8], 4, 4, 1).unwrap_err();
        assert!(matches!(e, PictureError::Damaged(_)));
    }

    #[test]
    fn signed_bc4_spans_minus_one_to_one() {
        // e0 = 127 (1.0), e1 = −127 (−1.0), all indices 0 → 1.0 → 255.
        let block = [127u8, 0x81, 0, 0, 0, 0, 0, 0];
        let s = decode(Texel::Bc4 { signed: true }, &block, 4, 4, 1).unwrap();
        assert_eq!(s.texel(3, 3)[0], 1.0);
        let block = [0x81u8, 127, 0, 0, 0, 0, 0, 0];
        let s = decode(Texel::Bc4 { signed: true }, &block, 4, 4, 1).unwrap();
        assert_eq!(s.texel(0, 0)[0], 0.0);
    }
}
