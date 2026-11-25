//! Network services for Bhippi OS: agent CLI update checks.
//!
//! All functions are blocking; call them from a background thread.

mod cli_updates;
mod error;
mod http;

pub use cli_updates::{
    CLI_SOURCES, CliSource, UpdateStatus, check_update, cli_source, compare_versions,
    latest_npm_version, parse_version, update_with_npm,
};
pub use error::ServiceError;
