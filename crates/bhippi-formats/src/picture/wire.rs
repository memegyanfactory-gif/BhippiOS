//! Pictures as bytes, for the app's picture worker process: an [`Info`], a
//! [`Surface`], animation [`Frame`]s or a [`PictureError`], each one
//! message. Little-endian; strings are a u32 length and UTF-8.

use super::{Frame, Info, PictureError, Pixels, Surface};

/// What one message holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Info(Info),
    Surface(Surface),
    /// A surface shrunk from a full-size image of `full` pixels.
    Decoded {
        full: (u32, u32),
        surface: Surface,
    },
    Frames(Vec<Frame>),
    Error(PictureError),
}

const MAGIC: &[u8; 4] = b"BHPX";
const VERSION: u8 = 1;

struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
    }
    fn strs(&mut self, v: &[String]) {
        self.u32(v.len() as u32);
        for s in v {
            self.str(s);
        }
    }
    fn surface(&mut self, s: &Surface) {
        self.u32(s.width);
        self.u32(s.height);
        match &s.pixels {
            Pixels::Rgba8(p) => {
                self.u8(0);
                self.0.extend_from_slice(p);
            }
            Pixels::Rgba16(p) => {
                self.u8(1);
                self.0.reserve(p.len() * 2);
                for v in p {
                    self.0.extend_from_slice(&v.to_le_bytes());
                }
            }
            Pixels::RgbaF32(p) => {
                self.u8(2);
                self.0.reserve(p.len() * 4);
                for v in p {
                    self.0.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
    }
}

/// One message as bytes.
pub fn encode(m: &Message) -> Vec<u8> {
    let mut w = Writer(Vec::new());
    w.0.extend_from_slice(MAGIC);
    w.u8(VERSION);
    match m {
        Message::Info(i) => {
            w.u8(0);
            w.str(&i.format);
            w.str(i.codec.as_deref().unwrap_or(""));
            w.u8(u8::from(i.codec.is_some()));
            w.u32(i.width);
            w.u32(i.height);
            w.str(&i.bit_depth);
            w.str(&i.colour_space);
            w.str(&i.channels);
            w.u8(u8::from(i.has_alpha));
            w.u8(u8::from(i.hdr));
            w.strs(&i.parts);
            w.str(&i.part_label);
            for v in [i.mips, i.layers, i.faces, i.depth, i.frames] {
                w.u32(v);
            }
            w.u64(i.file_size);
            w.strs(&i.notes);
        }
        Message::Surface(s) => {
            w.u8(1);
            w.surface(s);
        }
        Message::Decoded { full, surface } => {
            w.u8(4);
            w.u32(full.0);
            w.u32(full.1);
            w.surface(surface);
        }
        Message::Frames(frames) => {
            w.u8(2);
            w.u32(frames.len() as u32);
            for f in frames {
                w.u32(f.delay_ms);
                w.surface(&f.surface);
            }
        }
        Message::Error(e) => {
            w.u8(3);
            w.u8(match e {
                PictureError::Damaged(_) => 0,
                PictureError::Unsupported(_) => 1,
                PictureError::Unreadable(_) => 2,
            });
            w.str(e.message());
        }
    }
    w.0
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

type R<T> = Result<T, String>;

impl Reader<'_> {
    fn take(&mut self, n: usize) -> R<&[u8]> {
        let end =
            self.at.checked_add(n).filter(|e| *e <= self.b.len()).ok_or("message cut short")?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }
    fn u64(&mut self) -> R<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8")))
    }
    fn str(&mut self) -> R<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|e| e.to_string())
    }
    fn strs(&mut self) -> R<Vec<String>> {
        let n = self.u32()?;
        (0..n).map(|_| self.str()).collect()
    }
    fn surface(&mut self) -> R<Surface> {
        let width = self.u32()?;
        let height = self.u32()?;
        let n = (width as usize)
            .checked_mul(height as usize)
            .and_then(|v| v.checked_mul(4))
            .ok_or("too big")?;
        let pixels = match self.u8()? {
            0 => Pixels::Rgba8(self.take(n)?.to_vec()),
            1 => Pixels::Rgba16(
                self.take(n * 2)?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect(),
            ),
            2 => Pixels::RgbaF32(
                self.take(n * 4)?
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_le_bytes(*c))
                    .collect(),
            ),
            k => return Err(format!("unknown pixel kind {k}")),
        };
        Ok(Surface { width, height, pixels })
    }
}

/// A message back from its bytes.
pub fn decode(b: &[u8]) -> Result<Message, String> {
    let mut r = Reader { b, at: 0 };
    if r.take(4)? != MAGIC || r.u8()? != VERSION {
        return Err("not a picture message".into());
    }
    Ok(match r.u8()? {
        0 => {
            let format = r.str()?;
            let codec = r.str()?;
            let has_codec = r.u8()? != 0;
            let mut i = Info {
                format,
                codec: has_codec.then_some(codec),
                width: r.u32()?,
                height: r.u32()?,
                bit_depth: r.str()?,
                colour_space: r.str()?,
                channels: r.str()?,
                has_alpha: r.u8()? != 0,
                hdr: r.u8()? != 0,
                parts: r.strs()?,
                part_label: r.str()?,
                ..Default::default()
            };
            i.mips = r.u32()?;
            i.layers = r.u32()?;
            i.faces = r.u32()?;
            i.depth = r.u32()?;
            i.frames = r.u32()?;
            i.file_size = r.u64()?;
            i.notes = r.strs()?;
            Message::Info(i)
        }
        1 => Message::Surface(r.surface()?),
        4 => {
            let full = (r.u32()?, r.u32()?);
            Message::Decoded { full, surface: r.surface()? }
        }
        2 => {
            let n = r.u32()?;
            let mut frames = Vec::new();
            for _ in 0..n {
                let delay_ms = r.u32()?;
                frames.push(Frame { delay_ms, surface: r.surface()? });
            }
            Message::Frames(frames)
        }
        3 => {
            let kind = r.u8()?;
            let text = r.str()?;
            Message::Error(match kind {
                0 => PictureError::Damaged(text),
                1 => PictureError::Unsupported(text),
                _ => PictureError::Unreadable(text),
            })
        }
        k => return Err(format!("unknown message {k}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let info = Info {
            format: "OpenEXR".into(),
            codec: Some("PIZ".into()),
            width: 3,
            height: 2,
            parts: vec!["a".into(), "b".into()],
            notes: vec!["n".into()],
            hdr: true,
            frames: 1,
            file_size: 99,
            ..Default::default()
        };
        let surfaces = [
            Surface::rgba8(1, 1, vec![1, 2, 3, 4]),
            Surface { width: 1, height: 1, pixels: Pixels::Rgba16(vec![1, 2, 3, 65535]) },
            Surface { width: 1, height: 1, pixels: Pixels::RgbaF32(vec![0.5, 2.0, -1.0, 1.0]) },
        ];
        let mut all = vec![
            Message::Info(info),
            Message::Error(PictureError::Unsupported("x".into())),
            Message::Frames(vec![Frame { surface: surfaces[0].clone(), delay_ms: 70 }]),
            Message::Decoded { full: (640, 480), surface: surfaces[0].clone() },
        ];
        all.extend(surfaces.into_iter().map(Message::Surface));
        for m in all {
            assert_eq!(decode(&encode(&m)).unwrap(), m);
        }
        assert!(decode(b"BHPX\x01\x01\x05").is_err());
    }
}
