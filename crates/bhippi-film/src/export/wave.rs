//! WAV files: every sample as it is.

use std::io::{self, Write};

use crate::sound::{RATE, Stereo};

/// Every number in the beginning of a WAV file ends here.
const MOST: u64 = u32::MAX as u64 - 1_024;

pub struct Wave<W> {
    to: W,
    /// 16 or 24 bits a sample.
    fine: bool,
    bytes: Vec<u8>,
}

impl<W: Write> Wave<W> {
    /// `length`: how many samples there will be. None: such a file cannot be
    /// that large.
    pub fn new(mut to: W, fine: bool, length: u64) -> io::Result<Option<Self>> {
        let each: u16 = if fine { 6 } else { 4 };
        let data = length * u64::from(each);
        if data > MOST {
            return Ok(None);
        }
        let data = data as u32;
        // With more than 16 bits the longer form is the right one.
        let about: u32 = if fine { 40 } else { 16 };
        to.write_all(b"RIFF")?;
        to.write_all(&(20 + about + data).to_le_bytes())?;
        to.write_all(b"WAVEfmt ")?;
        to.write_all(&about.to_le_bytes())?;
        to.write_all(&if fine { 0xfffe_u16 } else { 1 }.to_le_bytes())?;
        to.write_all(&2_u16.to_le_bytes())?;
        to.write_all(&RATE.to_le_bytes())?;
        to.write_all(&(RATE * u32::from(each)).to_le_bytes())?;
        to.write_all(&each.to_le_bytes())?;
        let bits = each * 4;
        to.write_all(&bits.to_le_bytes())?;
        if fine {
            to.write_all(&22_u16.to_le_bytes())?;
            to.write_all(&bits.to_le_bytes())?;
            // Left and right, then the long name of plain numbers.
            to.write_all(&3_u32.to_le_bytes())?;
            to.write_all(&[1, 0, 0, 0, 0, 0, 16, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71])?;
        }
        to.write_all(b"data")?;
        to.write_all(&data.to_le_bytes())?;
        Ok(Some(Self { to, fine, bytes: Vec::new() }))
    }

    pub fn add(&mut self, all: &[Stereo]) -> io::Result<()> {
        self.bytes.clear();
        for v in all.iter().flatten() {
            if self.fine {
                let v = (v * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                self.bytes.extend(&v.to_le_bytes()[..3]);
            } else {
                let v = (v * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
                self.bytes.extend(v.to_le_bytes());
            }
        }
        self.to.write_all(&self.bytes)
    }

    pub fn end(mut self) -> io::Result<W> {
        self.to.flush()?;
        Ok(self.to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound;

    #[test]
    fn samples_come_back_from_their_file() {
        let all: Vec<Stereo> = (0..48_000)
            .map(|i| [(i as f32 * 0.05).sin() * 0.9, (i as f32 * 0.013).cos() * 0.4])
            .collect();
        for (fine, near) in [(true, 2e-7), (false, 2e-5)] {
            let mut w = Wave::new(Vec::new(), fine, all.len() as u64).unwrap().unwrap();
            all.chunks(1_234).for_each(|c| w.add(c).unwrap());
            let file = w.end().unwrap();
            let name = format!("bhippi-wave-{fine}-{}.wav", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::write(&path, file).unwrap();
            let mut back = Vec::new();
            let n = sound::decode(&path, |s, _| {
                back.extend_from_slice(s);
                true
            });
            std::fs::remove_file(&path).unwrap();
            assert_eq!(n.unwrap(), 48_000);
            let far = all.iter().flatten().zip(back.iter().flatten());
            let far = far.fold(0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(far <= near, "{fine}: {far}");
        }
        assert!(Wave::new(Vec::new(), true, 800_000_000).unwrap().is_none());
    }
}
