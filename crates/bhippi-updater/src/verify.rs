//! Checking a download: its SHA-256 against the release's `.sha256` asset,
//! then the release's ed25519 signature over that hash with the public key
//! built into the app. The private key lives outside the repo (on the
//! release PC at `%USERPROFILE%\.bhippi\release-signing.key`, and as the
//! `BHIPPI_SIGNING_KEY` Actions secret).
//!
//! What is signed is [`signed_message`]: a fixed prefix, the asset's file
//! name and its lowercase hex SHA-256, one per line. Binding the name stops a
//! signed installer being passed off as the app exe.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::UpdateError;

/// The release-signing public key (hex). Its private half was generated with
/// `cargo xtask keygen` and is not in the repo.
pub const PUBLIC_KEY_HEX: &str = "f99bcb7ecb84733ed76233fa02124ec349b9bd0cf008ccaf9624da9c5250749c";

const PREFIX: &str = "bhippi-release-v1";

/// The bytes a release signature covers.
pub fn signed_message(file_name: &str, sha256_hex: &str) -> Vec<u8> {
    format!("{PREFIX}\n{file_name}\n{}\n", sha256_hex.to_ascii_lowercase()).into_bytes()
}

/// Lowercase hex SHA-256 of everything `reader` yields.
pub fn sha256_reader(mut reader: impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    sha256_reader(File::open(path)?)
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The hash in a `.sha256` file: either the bare hex, or `sha256sum` style
/// lines (`<hex>  <name>` or `<hex> *<name>`), where the line for `file_name`
/// wins.
pub fn parse_sha256_file(text: &str, file_name: &str) -> Option<String> {
    let is_hash = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    let mut bare = None;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        if !is_hash(hash) {
            continue;
        }
        match parts.next().map(|n| n.trim_start_matches('*')) {
            Some(name) if name == file_name => return Some(hash.to_ascii_lowercase()),
            Some(_) => {}
            None => bare = bare.or_else(|| Some(hash.to_ascii_lowercase())),
        }
    }
    bare
}

fn decode_32(hex_text: &str) -> Option<[u8; 32]> {
    hex::decode(hex_text.trim()).ok()?.try_into().ok()
}

/// The public key matching a private key seed.
pub fn public_key_hex(seed_hex: &str) -> Option<String> {
    let seed = decode_32(seed_hex)?;
    Some(hex::encode(SigningKey::from_bytes(&seed).verifying_key().to_bytes()))
}

/// Signs `file_name` with hash `sha256_hex`; returns the hex signature.
pub fn sign(seed_hex: &str, file_name: &str, sha256_hex: &str) -> Option<String> {
    let key = SigningKey::from_bytes(&decode_32(seed_hex)?);
    Some(hex::encode(key.sign(&signed_message(file_name, sha256_hex)).to_bytes()))
}

/// Checks a hex signature (whitespace ignored) with a hex public key.
pub fn verify_signature(
    public_key_hex: &str,
    file_name: &str,
    sha256_hex: &str,
    signature_text: &str,
) -> Result<(), UpdateError> {
    let key = decode_32(public_key_hex)
        .and_then(|k| VerifyingKey::from_bytes(&k).ok())
        .ok_or(UpdateError::BadSignature)?;
    let compact: String = signature_text.split_whitespace().collect();
    let bytes: [u8; 64] = hex::decode(compact)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or(UpdateError::BadSignature)?;
    key.verify(&signed_message(file_name, sha256_hex), &Signature::from_bytes(&bytes))
        .map_err(|_| UpdateError::BadSignature)
}

/// Checks a downloaded file end to end against the release's `.sha256` text
/// and `.sig` text, with `public_key_hex` (normally [`PUBLIC_KEY_HEX`]).
/// Returns the file's hash.
pub fn verify_download(
    path: &Path,
    file_name: &str,
    sha256_text: &str,
    signature_text: &str,
    public_key_hex: &str,
) -> Result<String, UpdateError> {
    let expected = parse_sha256_file(sha256_text, file_name)
        .ok_or_else(|| UpdateError::Parse(format!("no SHA-256 for {file_name}")))?;
    let actual = sha256_file(path)?;
    if actual != expected {
        return Err(UpdateError::Checksum { expected, actual });
    }
    verify_signature(public_key_hex, file_name, &actual, signature_text)?;
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";

    #[test]
    fn sha256_matches_known_value() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(sha256_reader(&b"abc"[..]).unwrap(), sha256_bytes(b"abc"));
    }

    #[test]
    fn sha256_files_in_both_styles() {
        let hash = sha256_bytes(b"x");
        assert_eq!(parse_sha256_file(&format!("{hash}\n"), "a.exe"), Some(hash.clone()));
        let upper = hash.to_uppercase();
        assert_eq!(parse_sha256_file(&format!("{upper}  a.exe"), "a.exe"), Some(hash.clone()));
        let other = sha256_bytes(b"y");
        let sums = format!("{other}  b.zip\n{hash} *a.exe\n");
        assert_eq!(parse_sha256_file(&sums, "a.exe"), Some(hash));
        assert_eq!(parse_sha256_file(&sums, "c.exe"), None);
        assert_eq!(parse_sha256_file("not a hash", "a.exe"), None);
    }

    #[test]
    fn signatures_verify_and_bind_name_and_hash() {
        let public = public_key_hex(SEED).unwrap();
        let hash = sha256_bytes(b"release bytes");
        let sig = sign(SEED, "bhippi-x64.exe", &hash).unwrap();
        assert_eq!(sig.len(), 128);
        verify_signature(&public, "bhippi-x64.exe", &hash, &sig).unwrap();
        // Wrapped over lines is fine.
        let wrapped = format!("{}\n{}\n", &sig[..64], &sig[64..]);
        verify_signature(&public, "bhippi-x64.exe", &hash, &wrapped).unwrap();
        // Another name, another hash, a flipped bit or another key all fail.
        let bad = |r: Result<(), UpdateError>| assert_eq!(r, Err(UpdateError::BadSignature));
        bad(verify_signature(&public, "BhippiOS-Setup.exe", &hash, &sig));
        bad(verify_signature(&public, "bhippi-x64.exe", &sha256_bytes(b"other"), &sig));
        let mut flipped = sig.clone().into_bytes();
        flipped[10] = if flipped[10] == b'0' { b'1' } else { b'0' };
        bad(verify_signature(
            &public,
            "bhippi-x64.exe",
            &hash,
            std::str::from_utf8(&flipped).unwrap(),
        ));
        let other_key = public_key_hex(&"11".repeat(32)).unwrap();
        bad(verify_signature(&other_key, "bhippi-x64.exe", &hash, &sig));
        bad(verify_signature(&public, "bhippi-x64.exe", &hash, "zz"));
    }

    #[test]
    fn downloads_are_checked_end_to_end() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bhippi-x64.exe");
        std::fs::write(&path, b"new app").unwrap();
        let hash = sha256_bytes(b"new app");
        let public = public_key_hex(SEED).unwrap();
        let sig = sign(SEED, "bhippi-x64.exe", &hash).unwrap();
        let sums = format!("{hash}  bhippi-x64.exe\n");
        assert_eq!(verify_download(&path, "bhippi-x64.exe", &sums, &sig, &public), Ok(hash));

        std::fs::write(&path, b"tampered").unwrap();
        assert!(matches!(
            verify_download(&path, "bhippi-x64.exe", &sums, &sig, &public),
            Err(UpdateError::Checksum { .. })
        ));
    }

    #[test]
    fn embedded_public_key_is_a_valid_point() {
        let key = decode_32(PUBLIC_KEY_HEX).expect("64 hex chars");
        assert!(VerifyingKey::from_bytes(&key).is_ok());
    }
}
