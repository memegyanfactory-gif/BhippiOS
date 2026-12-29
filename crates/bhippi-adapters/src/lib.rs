//! Agent adapters: one per CLI transport.
//!
//! - [`AcpAdapter`]: any CLI that speaks the Agent Client Protocol on stdio.
//! - [`ClaudeAdapter`]: Claude Code through its stream-JSON mode.
//! - [`CodexAdapter`]: the OpenAI Codex CLI through `codex app-server`.

mod acp;
mod attach;
pub mod auto_compact;
mod claude;
mod codex;
pub mod locate;
mod plan_text;
pub use plan_text::GUIDE as PLAN_TEXT_GUIDE;
mod process;
pub mod tool_images;

pub use acp::{
    AcpAdapter, AcpAgentConfig, DEFAULT_STARTUP_TIMEOUT, builtin_acp_agents,
    delete_opencode_sessions,
};
pub use claude::{CLAUDE_STARTUP_TIMEOUT, ClaudeAdapter};
pub use codex::{CODEX_STARTUP_TIMEOUT, CodexAdapter};
