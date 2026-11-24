//! Agent adapters: one per CLI transport.
//!
//! - [`AcpAdapter`]: any CLI that speaks the Agent Client Protocol on stdio.

mod acp;
mod process;

pub use acp::{AcpAdapter, AcpAgentConfig, DEFAULT_STARTUP_TIMEOUT, builtin_acp_agents};
