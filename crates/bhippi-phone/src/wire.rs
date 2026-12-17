//! How messages and files are made small for the phone's Wi-Fi.

use std::io::Write;

use flate2::Compression;
use flate2::write::{DeflateEncoder, GzEncoder};
use serde_json::Value;

/// JSON at least this long is worth packing.
const PACK_FROM: usize = 900;

/// The first byte of a binary message: packed JSON, or a picture of the
/// viewport (see [`crate::viewport`]).
pub const PACKED: u8 = 1;
pub const PICTURE: u8 = 2;

/// One message as it goes on the socket.
#[derive(Debug, Clone, PartialEq)]
pub enum Wire {
    Text(String),
    Binary(Vec<u8>),
}

/// `value` as text, or deflated after a [`PACKED`] byte when the phone can
/// unpack it and it pays.
pub fn encode(value: &Value, packs: bool) -> Wire {
    let text = value.to_string();
    if !packs || text.len() < PACK_FROM {
        return Wire::Text(text);
    }
    let mut out = DeflateEncoder::new(vec![PACKED], Compression::new(5));
    match out.write_all(text.as_bytes()).and_then(|()| out.finish()) {
        Ok(bytes) if bytes.len() < text.len() => Wire::Binary(bytes),
        _ => Wire::Text(text),
    }
}

/// `bytes` as gzip, when that is smaller.
pub fn gzip(bytes: &[u8], level: u32) -> Option<Vec<u8>> {
    let mut out = GzEncoder::new(Vec::new(), Compression::new(level));
    out.write_all(bytes).ok()?;
    out.finish().ok().filter(|z| z.len() < bytes.len())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn long_messages_are_packed_for_phones_that_can_unpack() {
        let long = serde_json::json!({"t":"chat","text":"the same words ".repeat(200)});
        let Wire::Binary(bytes) = encode(&long, true) else { panic!("packed") };
        assert_eq!(bytes[0], PACKED);
        assert!(bytes.len() * 10 < long.to_string().len());
        let mut text = String::new();
        flate2::read::DeflateDecoder::new(&bytes[1..]).read_to_string(&mut text).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), long);
        assert_eq!(encode(&long, false), Wire::Text(long.to_string()));
        let short = serde_json::json!({"t":"pong"});
        assert_eq!(encode(&short, true), Wire::Text(short.to_string()));
    }
}
