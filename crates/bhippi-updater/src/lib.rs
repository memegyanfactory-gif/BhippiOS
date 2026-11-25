//! Bhippi's own updater. Releases come from the private repo's GitHub
//! Releases, read with a fine-grained, read-only token the user pastes in
//! Settings › Updates (kept in Windows Credential Manager by the app; this
//! crate only receives it per call and never logs or stores it).
//!
//! - [`version`]: tags, semver comparison and the Stable / Beta channels.
//! - [`github`]: the REST calls (token test, latest release, asset download)
//!   behind the [`http::Http`] trait, so tests run on fixtures.
//! - [`verify`]: SHA-256 and the ed25519 release signature (public key embedded).
//! - [`apply`]: swapping the running exe, the start-up guard that rolls back a
//!   version that does not start, and cleaning up afterwards.
//!
//! A release carries, for the updater: `bhippi-x64.exe`, `bhippi-x64.exe.sha256`
//! and `bhippi-x64.exe.sig` (plus the installer and portable zip for people).

pub mod apply;
pub mod github;
pub mod http;
pub mod verify;
pub mod version;

use std::time::Duration;

pub use apply::{Marker, MarkerState, StartupState};
pub use github::{CheckResult, GitHub, Release, Update};
pub use http::{Http, UreqHttp, offline};
pub use version::Channel;

/// The private repo releases come from.
pub const OWNER: &str = "memegyanfactory-gif";
pub const REPO: &str = "BhippiOS";
/// The Credential Manager entry (service `BhippiOS`) holding the token.
pub const TOKEN_SECRET: &str = "github-update-token";
/// The release asset the updater downloads: the bare app executable.
pub const UPDATE_ASSET: &str = "bhippi-x64.exe";
/// How often a running app checks again.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// This build's version.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Everything that can go wrong. Messages never contain the token.
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum UpdateError {
    #[error("offline mode (BHIPPI_OFFLINE): no update checks")]
    Offline,
    #[error("token needed: add a GitHub token in Settings › Updates")]
    TokenMissing,
    #[error("GitHub rejected the token (expired or revoked)")]
    TokenRejected,
    #[error("the token cannot read {OWNER}/{REPO} (give it Contents: Read-only on that repo)")]
    NoAccess,
    #[error("GitHub's rate limit was hit; try again later")]
    RateLimited,
    #[error("network: {0}")]
    Network(String),
    #[error("GitHub answered HTTP {0}")]
    Status(u16),
    #[error("could not read GitHub's answer: {0}")]
    Parse(String),
    #[error("the release has no {0} asset")]
    MissingAsset(String),
    #[error("the download's SHA-256 does not match (expected {expected}, got {actual})")]
    Checksum { expected: String, actual: String },
    #[error("the release signature is not valid; the download was deleted")]
    BadSignature,
    #[error("file: {0}")]
    Io(String),
    #[error("could not apply the update: {0}")]
    Apply(String),
}

impl From<std::io::Error> for UpdateError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}
