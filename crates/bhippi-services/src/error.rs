use thiserror::Error;

/// Why a device location could not be obtained.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LocationError {
    /// Windows denied access, or Location Services are switched off.
    #[error("location access denied or location services are off")]
    PermissionDenied,
    /// No position arrived within the timeout.
    #[error("timed out waiting for the device location")]
    TimedOut,
    /// No location provider, unsupported platform, or an unexpected failure.
    #[error("device location unavailable: {0}")]
    Unavailable(String),
}

/// Errors from the weather and location services.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ServiceError {
    /// Transport-level failure (DNS, connect, timeout, non-2xx status).
    #[error("network error: {0}")]
    Network(String),
    /// The server answered but the body was not what we expected.
    #[error("unexpected response: {0}")]
    Parse(String),
    /// Geocoding found no matching place.
    #[error("no place found for \"{0}\"")]
    NotFound(String),
    /// The caller supplied unusable input (e.g. an empty city).
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// Device location failed.
    #[error(transparent)]
    Location(#[from] LocationError),
}
