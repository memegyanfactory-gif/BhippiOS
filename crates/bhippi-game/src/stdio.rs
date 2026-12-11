//! `bhippi.exe --game-mcp`: the game tools as a stdio MCP server on the
//! current folder, for agent CLIs started outside Bhippi (GameBench runs).
//! The app's own chats get the same tools over its HTTP server instead.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use bhippi_mcp::rpc::{self, Caller};

use crate::PlayerOptions;
use crate::agent::GameTools;

/// Serves until stdin closes. Every caller works on `folder`.
pub fn run(folder: PathBuf, player: Arc<dyn Fn() -> PlayerOptions + Send + Sync>) {
    let tools = GameTools::new(Arc::new(move |_: &str| Some(folder.clone())), player).unattended();
    let caller = Caller { chat_id: Some("game-mcp".into()), name: "Agent".into() };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(message) => rpc::handle(&tools, &caller, &message),
            Err(_) => {
                Some(rpc::error_response(serde_json::Value::Null, rpc::PARSE_ERROR, "not JSON"))
            }
        };
        if let Some(reply) = reply {
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
}
