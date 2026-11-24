//! Minimal 16-bit PCM WAV writing and reading (Deepgram uploads, synthesised
//! speech, tests).

/// f32 samples (−1..1) to 16-bit PCM.
pub fn to_pcm16(samples: &[f32]) -> Vec<i16> {
    samples.iter().map(|s| (s.clamp(-1., 1.) * f32::from(i16::MAX)) as i16).collect()
}

/// A mono 16-bit WAV file.
pub fn encode(samples: &[f32], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in to_pcm16(samples) {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Decoded audio: interleaved samples, rate and channel count.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub samples: Vec<f32>,
    pub rate: u32,
    pub channels: u16,
}

/// Reads a 16-bit PCM WAV (the format Windows speech synthesis writes).
pub fn decode(bytes: &[u8]) -> Option<Decoded> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |i: usize| Some(u16::from_le_bytes(bytes.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    let mut at = 12;
    let mut format = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32_at(at + 4)? as usize;
        let body = at + 8;
        if id == b"fmt " {
            let (tag, channels, rate, bits) =
                (u16_at(body)?, u16_at(body + 2)?, u32_at(body + 4)?, u16_at(body + 14)?);
            // 1 = PCM; 0xFFFE = extensible (PCM inside for these files).
            if !(tag == 1 || tag == 0xFFFE) || bits != 16 {
                return None;
            }
            format = Some((channels, rate));
        } else if id == b"data" {
            let (channels, rate) = format?;
            let end = (body + len).min(bytes.len());
            let samples = bytes[body..end]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.)
                .collect();
            return Some(Decoded { samples, rate, channels });
        }
        at = body + len + (len & 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let samples: Vec<f32> = (0..1600).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect();
        let bytes = encode(&samples, 16_000);
        assert_eq!(bytes.len(), 44 + 3200);
        let decoded = decode(&bytes).unwrap();
        assert_eq!((decoded.rate, decoded.channels), (16_000, 1));
        assert_eq!(decoded.samples.len(), samples.len());
        for (a, b) in decoded.samples.iter().zip(&samples) {
            assert!((a - b).abs() < 1e-3);
        }
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(decode(b"not a wav file at all"), None);
        let mut bytes = encode(&[0.1; 10], 16_000);
        bytes[34] = 8; // 8-bit
        assert_eq!(decode(&bytes), None);
    }
}
