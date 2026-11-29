//! Token estimates for what Bhippi's MCP server adds to every model request
//! (see `docs/token-audit.md`). Agents send each tool's name, description and
//! JSON schema, plus the server instructions, with every request (Claude Code
//! defers the schemas behind tool search, but Codex and ACP agents do not).
//!
//! The estimate is characters / 4 of the JSON the API sees, which tracks the
//! real tokenizers closely enough to catch regressions.

use serde_json::{Value, json};

/// Tokens of `text`, estimated as characters / 4 (rounded up).
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

/// Estimated tokens of tool definitions as an API request carries them
/// (`name`, `description`, `input_schema`).
pub fn tool_tokens(tools: &[Value]) -> usize {
    tools
        .iter()
        .map(|t| {
            let api = json!({
                "name": t["name"],
                "description": t["description"],
                "input_schema": t["inputSchema"],
            });
            estimate_tokens(&api.to_string())
        })
        .sum()
}
