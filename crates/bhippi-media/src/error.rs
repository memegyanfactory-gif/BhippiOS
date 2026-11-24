//! Typed errors for everything in this crate. Nothing here panics on a bad file.

use std::path::PathBuf;

/// Why opening, decoding or thumbnailing a wallpaper failed.
#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    /// The file does not exist (or is not a file).
    #[error("file not found: {0}")]
    NotFound(PathBuf),

    /// The container or codec is not something Media Foundation / `image` can decode
    /// on this machine (e.g. HEVC without the extension, a text file renamed to .mp4).
    #[error("unsupported media {path}: {detail}")]
    Unsupported { path: PathBuf, detail: String },

    /// The decoder started but failed (corrupt stream, device lost, driver error...).
    #[error("decoder failure during {context}: {message} (HRESULT 0x{hresult:08X})")]
    Decoder { context: &'static str, hresult: u32, message: String },

    /// A still image could not be decoded.
    #[error("image decode failed for {path}: {detail}")]
    Image { path: PathBuf, detail: String },

    /// Reading a file failed for a reason other than "not found".
    #[error("I/O error for {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// The background decode thread is gone (it failed or panicked).
    #[error("the decode thread stopped unexpectedly")]
    ThreadGone,

    /// This build has no video backend (non-Windows targets).
    #[error("video playback is not supported on this platform")]
    PlatformUnsupported,
}

impl MediaError {
    /// True when the caller should fall back to a still/plain wallpaper rather than retry.
    pub fn is_unsupported(&self) -> bool {
        matches!(self, MediaError::Unsupported { .. } | MediaError::PlatformUnsupported)
    }
}

/// Check that `path` points at an existing file, mapping the failure to a typed error.
pub(crate) fn check_file(path: &std::path::Path) -> Result<(), MediaError> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(MediaError::NotFound(path.to_path_buf())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Err(MediaError::NotFound(path.to_path_buf()))
        }
        Err(source) => Err(MediaError::Io { path: path.to_path_buf(), source }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_not_found() {
        let err = check_file(std::path::Path::new("Z:/definitely/not/here.mp4")).unwrap_err();
        assert!(matches!(err, MediaError::NotFound(_)));
    }

    #[test]
    fn directory_is_not_found() {
        let dir = std::env::temp_dir();
        assert!(matches!(check_file(&dir), Err(MediaError::NotFound(_))));
    }

    #[test]
    fn unsupported_classification() {
        let e = MediaError::Unsupported { path: "x".into(), detail: "y".into() };
        assert!(e.is_unsupported());
        assert!(!MediaError::ThreadGone.is_unsupported());
    }
}
