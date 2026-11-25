//! The MCP streamable-HTTP transport, minimal: `POST /mcp/<chat id>` with a
//! JSON-RPC body answers with one JSON body (or `202` for notifications);
//! `GET` (a server-sent stream) is `405`, which the spec allows. Bound to
//! `127.0.0.1` only, a random bearer token per run, and browser `Origin`s
//! other than localhost are refused.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bhippi_protocol::{McpServerRef, StdioServer};
use serde_json::Value;

use crate::rpc::{self, Caller, ToolSet};

const MAX_HEADERS: usize = 64 * 1024;
const MAX_BODY: usize = 8 * 1024 * 1024;

/// Maps a chat id to its display (planet) name.
pub type NameResolver = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// A running server. It stops with the process.
pub struct McpServer {
    port: u16,
    token: String,
}

struct Ctx {
    tools: Arc<dyn ToolSet>,
    names: NameResolver,
    token: String,
}

impl McpServer {
    /// Starts serving on a free port of `127.0.0.1`.
    pub fn start(tools: Arc<dyn ToolSet>, names: NameResolver) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
        let ctx = Arc::new(Ctx { tools, names, token: token.clone() });
        std::thread::Builder::new().name("bhippi-mcp".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let ctx = ctx.clone();
                let _ = std::thread::Builder::new()
                    .name("bhippi-mcp-conn".into())
                    .spawn(move || serve_connection(stream, &ctx));
            }
        })?;
        Ok(Self { port, token })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// `127.0.0.1:port`, for the browser's block list.
    pub fn host_port(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// The endpoint a chat's agent talks to.
    pub fn url(&self, chat_id: &str) -> String {
        format!("http://127.0.0.1:{}/mcp/{chat_id}", self.port)
    }

    /// How a chat's agent reaches this server: HTTP, with the stdio bridge
    /// (`bridge_exe --mcp-bridge <url>`) for agents that only start stdio servers.
    pub fn server_ref(&self, chat_id: &str, bridge_exe: Option<&Path>) -> McpServerRef {
        let url = self.url(chat_id);
        McpServerRef {
            name: crate::SERVER_NAME.into(),
            url: url.clone(),
            headers: vec![("Authorization".into(), format!("Bearer {}", self.token))],
            stdio: bridge_exe.map(|exe| StdioServer {
                command: exe.to_string_lossy().into_owned(),
                args: vec!["--mcp-bridge".into(), url],
                env: vec![(crate::TOKEN_ENV.into(), self.token.clone())],
            }),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Response {
    pub status: u16,
    pub body: String,
    pub extra: Vec<(&'static str, String)>,
}

impl Response {
    fn json(status: u16, body: String) -> Self {
        Self { status, body, extra: Vec::new() }
    }

    fn rpc_error(status: u16, code: i64, message: &str) -> Self {
        Self::json(status, rpc::error_response(Value::Null, code, message).to_string())
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Error",
    }
}

fn serve_connection(stream: TcpStream, ctx: &Ctx) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(300)));
    let Ok(write_half) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    let mut writer = write_half;
    loop {
        let request = match read_request(&mut reader) {
            Ok(Some(request)) => request,
            Ok(None) => return,
            Err(err) => {
                let status = if err.kind() == io::ErrorKind::InvalidData { 413 } else { 400 };
                let _ = write_response(
                    &mut writer,
                    &Response::rpc_error(status, rpc::INVALID_REQUEST, &err.to_string()),
                    true,
                );
                return;
            }
        };
        let close = request.header("connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
        let response = respond(ctx, &request);
        if write_response(&mut writer, &response, close).is_err() || close {
            // End the connection now (FIN), not when the last handle to the
            // socket closes: a child process started while it was accepted
            // can hold a copy, and its exit would reset the connection
            // before the client has read the answer.
            let _ = writer.shutdown(std::net::Shutdown::Write);
            return;
        }
    }
}

fn write_response(out: &mut impl Write, response: &Response, close: bool) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\n",
        response.status,
        reason(response.status),
        response.body.len()
    );
    if !response.body.is_empty() {
        head.push_str("Content-Type: application/json\r\n");
    }
    for (name, value) in &response.extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if close {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");
    out.write_all(head.as_bytes())?;
    out.write_all(response.body.as_bytes())?;
    out.flush()
}

/// Reads one request; `None` at a clean end of the connection.
pub(crate) fn read_request(reader: &mut impl BufRead) -> io::Result<Option<Request>> {
    let mut line = String::new();
    // Tolerate blank lines between requests.
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        if !line.trim().is_empty() {
            break;
        }
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let mut request = Request { method, path, ..Request::default() };
    let mut size = line.len();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "headers cut short"));
        }
        size += line.len();
        if size > MAX_HEADERS {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "headers too large"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            request.headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    let chunked = request
        .header("transfer-encoding")
        .is_some_and(|t| t.to_ascii_lowercase().contains("chunked"));
    if chunked {
        request.body = read_chunked(reader)?;
    } else if let Some(length) = request.header("content-length") {
        let length: usize = length
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad Content-Length"))?;
        if length > MAX_BODY {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
        }
        request.body = vec![0; length];
        reader.read_exact(&mut request.body)?;
    }
    Ok(Some(request))
}

fn read_chunked(reader: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        reader.read_line(&mut line)?;
        let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or("0"), 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad chunk size"))?;
        if size == 0 {
            // Trailers end with a blank line.
            loop {
                line.clear();
                if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                    return Ok(body);
                }
            }
        }
        if body.len() + size > MAX_BODY {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..])?;
        line.clear();
        reader.read_line(&mut line)?;
    }
}

/// Only pages on this machine may call us from a browser.
fn origin_allowed(origin: &str) -> bool {
    let rest = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://"));
    let host = rest.map(|r| r.split(['/', ':']).next().unwrap_or_default());
    matches!(host, Some("127.0.0.1" | "localhost"))
}

/// Same-length comparison that does not stop at the first difference.
fn token_matches(given: &str, expected: &str) -> bool {
    given.len() == expected.len()
        && given.bytes().zip(expected.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

fn respond(ctx: &Ctx, request: &Request) -> Response {
    respond_with(&*ctx.tools, &ctx.names, &ctx.token, request)
}

pub(crate) fn respond_with(
    tools: &dyn ToolSet,
    names: &NameResolver,
    token: &str,
    request: &Request,
) -> Response {
    let path = request.path.split('?').next().unwrap_or_default();
    let chat_id = match path.strip_prefix("/mcp") {
        Some("") | Some("/") => None,
        Some(rest) if rest.starts_with('/') => Some(rest[1..].trim_end_matches('/').to_string()),
        _ => return Response::rpc_error(404, rpc::INVALID_REQUEST, "not found"),
    };
    if chat_id.as_deref().is_some_and(|id| {
        id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }) {
        return Response::rpc_error(404, rpc::INVALID_REQUEST, "not found");
    }
    if let Some(origin) = request.header("origin")
        && !origin_allowed(origin)
    {
        return Response::rpc_error(403, rpc::INVALID_REQUEST, "origin not allowed");
    }
    let given =
        request.header("authorization").and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("");
    if !token_matches(given.trim(), token) {
        let mut response = Response::rpc_error(401, rpc::INVALID_REQUEST, "missing or wrong token");
        response.extra.push(("WWW-Authenticate", "Bearer".into()));
        return response;
    }
    if !request.method.eq_ignore_ascii_case("POST") {
        let mut response = Response::rpc_error(405, rpc::INVALID_REQUEST, "only POST is supported");
        response.extra.push(("Allow", "POST".into()));
        return response;
    }
    let message: Value = match serde_json::from_slice(&request.body) {
        Ok(message) => message,
        Err(err) => return Response::rpc_error(400, rpc::PARSE_ERROR, &err.to_string()),
    };
    let caller = match chat_id {
        Some(id) => {
            Caller { name: names(&id).unwrap_or_else(|| "Agent".into()), chat_id: Some(id) }
        }
        None => Caller::anonymous(),
    };
    match rpc::handle(tools, &caller, &message) {
        Some(reply) => Response::json(200, reply.to_string()),
        None => Response::json(202, String::new()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::rpc::ToolOutput;

    struct WhoAmI;

    impl ToolSet for WhoAmI {
        fn list(&self, _: &Caller) -> Vec<Value> {
            vec![json!({ "name": "who", "inputSchema": { "type": "object" } })]
        }
        fn call(&self, caller: &Caller, _: &str, _: &Value) -> Option<ToolOutput> {
            Some(ToolOutput::text(format!("{:?} {}", caller.chat_id, caller.name)))
        }
    }

    fn names() -> NameResolver {
        Arc::new(|id: &str| (id == "c1").then(|| "Saturn".to_string()))
    }

    fn post(path: &str, auth: &str, body: &str) -> Request {
        Request {
            method: "POST".into(),
            path: path.into(),
            headers: vec![("Authorization".into(), auth.into())],
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn auth_paths_and_methods() {
        let call = |r: &Request| respond_with(&WhoAmI, &names(), "tok", r);
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        assert_eq!(call(&post("/mcp/c1", "Bearer tok", ping)).status, 200);
        assert_eq!(call(&post("/mcp", "Bearer tok", ping)).status, 200);
        assert_eq!(call(&post("/mcp/c1", "Bearer nope", ping)).status, 401);
        assert_eq!(call(&post("/mcp/c1", "", ping)).status, 401);
        assert_eq!(call(&post("/other", "Bearer tok", ping)).status, 404);
        assert_eq!(call(&post("/mcp/../x", "Bearer tok", ping)).status, 404);
        let mut get = post("/mcp/c1", "Bearer tok", "");
        get.method = "GET".into();
        assert_eq!(call(&get).status, 405);
        let mut evil = post("/mcp/c1", "Bearer tok", ping);
        evil.headers.push(("Origin".into(), "https://evil.example".into()));
        assert_eq!(call(&evil).status, 403);
        let mut local = post("/mcp/c1", "Bearer tok", ping);
        local.headers.push(("Origin".into(), "http://localhost:3000".into()));
        assert_eq!(call(&local).status, 200);
        assert_eq!(call(&post("/mcp/c1", "Bearer tok", "{oops")).status, 400);
        let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let accepted = call(&post("/mcp/c1", "Bearer tok", note));
        assert_eq!((accepted.status, accepted.body.as_str()), (202, ""));
    }

    #[test]
    fn the_path_names_the_calling_chat() {
        let call = |path: &str| {
            let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"who"}}"#;
            let reply = respond_with(&WhoAmI, &names(), "tok", &post(path, "Bearer tok", body));
            let value: Value = serde_json::from_str(&reply.body).unwrap();
            value["result"]["content"][0]["text"].as_str().unwrap().to_string()
        };
        assert_eq!(call("/mcp/c1"), "Some(\"c1\") Saturn");
        assert_eq!(call("/mcp/c2"), "Some(\"c2\") Agent");
        assert_eq!(call("/mcp"), "None Agent");
    }

    #[test]
    fn requests_parse_with_length_or_chunks() {
        let raw = "POST /mcp/c1 HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello\
                   POST /mcp HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n";
        let mut reader = io::Cursor::new(raw.as_bytes());
        let first = read_request(&mut reader).unwrap().unwrap();
        assert_eq!((first.method.as_str(), first.path.as_str()), ("POST", "/mcp/c1"));
        assert_eq!(first.header("host"), Some("x"));
        assert_eq!(first.body, b"hello");
        let second = read_request(&mut reader).unwrap().unwrap();
        assert_eq!(second.body, b"abcde");
        assert!(read_request(&mut reader).unwrap().is_none());
    }

    #[test]
    fn serves_over_tcp() {
        let server = McpServer::start(Arc::new(WhoAmI), names()).unwrap();
        let body = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#;
        let (status, reply) =
            crate::bridge::post(&server.host_port(), "/mcp/c1", server.token(), body).unwrap();
        assert_eq!(status, 200);
        let value: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(value["id"], 7);
        assert_eq!(value["result"]["tools"][0]["name"], "who");
        let server_ref = server.server_ref("c1", Some(Path::new("C:/bhippi.exe")));
        assert_eq!(server_ref.url, server.url("c1"));
        let stdio = server_ref.stdio.unwrap();
        assert_eq!(stdio.args, ["--mcp-bridge".to_string(), server.url("c1")]);
        assert_eq!(stdio.env[0].1, server.token());
    }
}
