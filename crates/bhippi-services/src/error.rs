use thiserror::Error;

/// Errors from the network services.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServiceError {
    /// Transport-level failure (DNS, connect, timeout, non-2xx status).
    #[error("network error: {0}")]
    Network(String),
    /// The server answered but the body was not what we expected.
    #[error("unexpected response: {0}")]
    Parse(String),
}
