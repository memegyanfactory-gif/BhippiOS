//! Bhippi's local MCP server. It speaks the MCP streamable-HTTP transport
//! (JSON responses, no server-sent streams) on `127.0.0.1` with a random
//! per-run bearer token, and offers the built-in browser to agents.
//!
//! - [`rpc`]: JSON-RPC / MCP message handling, independent of transport.
//! - [`chats`]: `handoff_create` for every chat and the Orchestrator's tools
//!   (projects and chats) for its own chat, over [`chats::ChatOps`].
//! - [`tools`]: the browser tools over [`tools::BrowserOps`] (implemented by
//!   [`bhippi_browser::BrowserHost`]).
//! - [`panel_tools`]: `panel` and `terminal`, which use the app's panels.
//! - [`http`]: the HTTP server; each chat gets its own path
//!   (`/mcp/<chat id>`) so tools know which chat is calling.
//! - [`bridge`]: a stdio-to-HTTP bridge for agents that only start stdio
//!   MCP servers (`bhippi --mcp-bridge <url>`, token in `BHIPPI_MCP_TOKEN`).

pub mod approvals;
pub mod apps;
pub mod bridge;
pub mod budget;
pub mod chats;
pub mod computer;
pub mod http;
pub mod lenient;
pub mod media;
pub mod mobile;
pub mod more_tools;
pub mod panel_tools;
mod reader;
pub mod rpc;
pub mod screen_file;
mod scripts;
pub mod spill;
pub mod team;
pub mod tools;
mod video;
pub mod widget_tools;

pub use approvals::{ApprovalAnswer, ApprovalPrompt, Approvals};
pub use apps::{AppTools, AppsOps, SystemApps};
pub use chats::{AllTools, ChatOps, ChatTools, CoreChatOps};
pub use computer::{ComputerOps, ComputerTools};
pub use http::McpServer;
pub use media::MediaTools;
pub use mobile::{MobileOps, MobileShot, MobileTools};
pub use panel_tools::{PanelOps, PanelTools};
pub use rpc::{Caller, ToolOutput, ToolSet};
pub use tools::{BrowserOps, BrowserTools};

/// The name agents see the server under (tools show as `mcp__bhippi__…`).
pub const SERVER_NAME: &str = "bhippi";
/// The environment variable the stdio bridge reads its token from.
pub const TOKEN_ENV: &str = "BHIPPI_MCP_TOKEN";
