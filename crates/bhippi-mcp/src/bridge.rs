//! `bhippi --mcp-bridge <url>`: a stdio MCP server that forwards each
//! JSON-RPC line from stdin to the app's HTTP server and prints the reply,
//! for agents that can only start stdio MCP servers. The token comes from
//! the `BHIPPI_MCP_TOKEN` environment variable, never the command line.

use std::io::{self, BufRead, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::Value;

use crate::rpc;

/// Splits `http://127.0.0.1:1234/mcp/x` into (`127.0.0.1:1234`, `/mcp/x`).
pub fn split_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("http://")?;
    let (host, path) =
        rest.split_once('/').map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    let local = host.starts_with("127.0.0.1:") || host.starts_with("localhost:");
    local.then(|| (host.to_string(), path))
}

/// Runs until stdin closes.
pub fn run(url: &str, token: &str) -> io::Result<()> {
    let (host, path) = split_url(url).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the bridge only talks to http://127.0.0.1:<port>",
        )
    })?;
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match post(&host, &path, token, &line) {
            Ok((_, body)) if body.trim().is_empty() => continue,
            Ok((_, body)) => body,
            Err(err) => {
                // Answer requests (not notifications) so the agent is not left waiting.
                let id =
                    serde_json::from_str::<Value>(&line).ok().and_then(|m| m.get("id").cloned());
                let Some(id) = id else { continue };
                rpc::error_response(id, -32000, &format!("Bhippi is not reachable: {err}"))
                    .to_string()
            }
        };
        writeln!(stdout, "{}", reply.trim())?;
        stdout.flush()?;
    }
    Ok(())
}

/// One `POST` on a fresh connection; the status and body.
pub fn post(host: &str, path: &str, token: &str, body: &str) -> io::Result<(u16, String)> {
    let mut stream = TcpStream::connect(host)?;
    // Long enough for a headless app run (up to an hour) or an approval card.
    stream.set_read_timeout(Some(Duration::from_secs(3900)))?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no HTTP status"))?;
    Ok((status, body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_split() {
        assert_eq!(
            split_url("http://127.0.0.1:4000/mcp/abc"),
            Some(("127.0.0.1:4000".into(), "/mcp/abc".into()))
        );
        assert_eq!(split_url("http://127.0.0.1:4000"), Some(("127.0.0.1:4000".into(), "/".into())));
        assert_eq!(split_url("https://127.0.0.1:4000/mcp"), None);
        assert_eq!(split_url("http://example.com:80/mcp"), None);
    }
}
