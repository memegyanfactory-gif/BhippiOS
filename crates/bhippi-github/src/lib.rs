//! GitHub for Bhippi OS (Settings › Git, the Session pane's Create PR, and
//! the updater when no update token is set).
//!
//! - [`device`]: the OAuth device flow. Bhippi asks GitHub for a code, shows
//!   it, opens github.com/login/device, and polls until the user approved
//!   it there (the user signs in on GitHub's own page; Bhippi never sees a
//!   password). A pure state machine decides what each poll answer means.
//! - [`api`]: the signed-in user and pull requests over the REST API.
//! - [`remote`]: which GitHub repository a git remote URL points at.
//! - [`http`]: the one place requests are made, behind a trait so tests use
//!   fixtures; it only ever talks to github.com and api.github.com over
//!   https, and `BHIPPI_OFFLINE` stops it.
//!
//! The device flow needs the client id of an OAuth App (GitHub › Settings ›
//! Developer settings › OAuth Apps, with "Enable Device Flow" ticked). The
//! user registers their own; Bhippi reads it from Settings › Git or the
//! `BHIPPI_GITHUB_CLIENT_ID` environment variable. Tokens are kept by the
//! app in Windows Credential Manager, never by this crate.

pub mod api;
pub mod device;
pub mod http;
pub mod remote;

pub use api::{NewPull, PullRequest, User};
pub use device::{DeviceCode, DeviceFlow, PollOutcome, Step};
pub use http::{Http, Reply, UreqHttp};
pub use remote::{RepoRef, parse_remote};

/// The Credential Manager entry (service `BhippiOS`) holding the token from
/// GitHub sign-in or a pasted personal access token.
pub const TOKEN_SECRET: &str = "github-token";
/// Where the OAuth App's client id may come from instead of the setting.
pub const CLIENT_ID_ENV: &str = "BHIPPI_GITHUB_CLIENT_ID";
/// The setting holding the OAuth App's client id.
pub const CLIENT_ID_KEY: &str = "github.client_id";
/// The signed-in account's login, shown in Settings › Git.
pub const LOGIN_KEY: &str = "github.login";
/// What Bhippi asks for: push to and open pull requests in your repositories
/// (private ones too), and read releases of the private update repo.
pub const SCOPES: &str = "repo";

/// The client id to use: the setting, else the environment variable.
pub fn client_id(setting: Option<&str>) -> Option<String> {
    setting
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| std::env::var(CLIENT_ID_ENV).ok().map(|s| s.trim().to_string()))
        .filter(|s| valid_client_id(s))
}

/// OAuth App client ids are short and plain (`Ov23li…` or 20 hex digits).
pub fn valid_client_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Everything that can go wrong. Messages never contain a token.
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum GitHubError {
    #[error("offline mode (BHIPPI_OFFLINE): GitHub is not contacted")]
    Offline,
    #[error("network: {0}")]
    Network(String),
    #[error("GitHub answered HTTP {0}")]
    Status(u16),
    #[error("could not read GitHub's answer: {0}")]
    Parse(String),
    #[error("GitHub rejected the token (expired or revoked): sign in again")]
    TokenRejected,
    #[error("the token may not do that (it needs the \"repo\" scope)")]
    Forbidden,
    #[error("{0}")]
    Refused(String),
}
