//! Reading and writing files the way they were: line endings (LF or CRLF)
//! and encoding (UTF-8, UTF-8 with BOM, UTF-16 with BOM, or a single-byte
//! fallback) are detected on load and restored on save. The buffer itself
//! always holds `\n`.

/// Files at least this big open read-only.
pub const LARGE_FILE: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub const fn label(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::Crlf => "CRLF",
        }
    }

    /// The platform's default for new files.
    pub fn native() -> Self {
        if cfg!(windows) { LineEnding::Crlf } else { LineEnding::Lf }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Bytes that are not UTF-8, read one byte per char (Latin-1).
    Latin1,
}

impl Encoding {
    pub const fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 with BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Latin1 => "Western (ISO 8859-1)",
        }
    }
}

/// A decoded file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The text with `\n` line breaks.
    pub text: String,
    pub line_ending: LineEnding,
    pub encoding: Encoding,
}

/// Decodes a file's bytes; `Err` for binary files.
pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let (raw, encoding) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Bom)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (utf16(rest, u16::from_le_bytes), Encoding::Utf16Le)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (utf16(rest, u16::from_be_bytes), Encoding::Utf16Be)
    } else {
        if bytes.iter().take(8192).any(|b| *b == 0) {
            return Err("It is a binary file.".into());
        }
        match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_string(), Encoding::Utf8),
            Err(_) => (bytes.iter().map(|&b| b as char).collect(), Encoding::Latin1),
        }
    };
    let crlf = raw.matches("\r\n").count();
    let lf = raw.matches('\n').count() - crlf;
    let line_ending = if crlf > lf {
        LineEnding::Crlf
    } else if lf == 0 && crlf == 0 {
        LineEnding::native()
    } else {
        LineEnding::Lf
    };
    let text = normalize(&raw);
    Ok(Decoded { text, line_ending, encoding })
}

/// `\r\n` and lone `\r` become `\n`.
pub fn normalize(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| read(*c)).collect();
    String::from_utf16_lossy(&units)
}

/// The bytes to write for `text` (with `\n` breaks).
pub fn encode(text: &str, line_ending: LineEnding, encoding: Encoding) -> Vec<u8> {
    let text = match line_ending {
        LineEnding::Lf => text.to_string(),
        LineEnding::Crlf => text.replace('\n', "\r\n"),
    };
    match encoding {
        Encoding::Utf8 => text.into_bytes(),
        Encoding::Utf8Bom => {
            let mut out = vec![0xEF, 0xBB, 0xBF];
            out.extend(text.into_bytes());
            out
        }
        Encoding::Utf16Le => {
            let mut out = vec![0xFF, 0xFE];
            out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            out
        }
        Encoding::Utf16Be => {
            let mut out = vec![0xFE, 0xFF];
            out.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
            out
        }
        Encoding::Latin1 => {
            text.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings_round_trip() {
        let crlf = b"one\r\ntwo\r\n";
        let d = decode(crlf).unwrap();
        assert_eq!(d.text, "one\ntwo\n");
        assert_eq!(d.line_ending, LineEnding::Crlf);
        assert_eq!(encode(&d.text, d.line_ending, d.encoding), crlf);
        let lf = b"one\ntwo";
        let d = decode(lf).unwrap();
        assert_eq!(d.line_ending, LineEnding::Lf);
        assert_eq!(encode(&d.text, d.line_ending, d.encoding), lf);
        // Mixed: the majority wins.
        let d = decode(b"a\r\nb\r\nc\n").unwrap();
        assert_eq!(d.line_ending, LineEnding::Crlf);
        assert_eq!(encode(&d.text, d.line_ending, d.encoding), b"a\r\nb\r\nc\r\n");
    }

    #[test]
    fn encodings_round_trip() {
        let bom = "\u{feff}héllo\n".as_bytes().to_vec();
        let d = decode(&bom).unwrap();
        assert_eq!(d.encoding, Encoding::Utf8Bom);
        assert_eq!(d.text, "héllo\n");
        assert_eq!(encode(&d.text, d.line_ending, d.encoding), bom);
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend("hi\r\n".encode_utf16().flat_map(u16::to_le_bytes));
        let d = decode(&utf16).unwrap();
        assert_eq!(
            (d.text.as_str(), d.encoding, d.line_ending),
            ("hi\n", Encoding::Utf16Le, LineEnding::Crlf)
        );
        assert_eq!(encode(&d.text, d.line_ending, d.encoding), utf16);
        let latin = vec![b'c', b'a', b'f', 0xE9];
        let d = decode(&latin).unwrap();
        assert_eq!((d.text.as_str(), d.encoding), ("café", Encoding::Latin1));
        assert_eq!(encode(&d.text, d.line_ending, d.encoding), latin);
    }

    #[test]
    fn binary_is_refused() {
        assert!(decode(&[0x7f, b'E', b'L', b'F', 0, 0, 1]).is_err());
    }
}
