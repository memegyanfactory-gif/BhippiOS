//! Agent adapters: one per CLI transport.
//!
//! - [`AcpAdapter`]: any CLI that speaks the Agent Client Protocol on stdio.
//! - [`ClaudeAdapter`]: Claude Code through its stream-JSON mode.

mod acp;
mod claude;
mod process;

pub use acp::{AcpAdapter, AcpAgentConfig, DEFAULT_STARTUP_TIMEOUT, builtin_acp_agents};
pub use claude::{CLAUDE_STARTUP_TIMEOUT, ClaudeAdapter};
