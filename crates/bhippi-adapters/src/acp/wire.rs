//! Newline-delimited JSON-RPC 2.0, the transport ACP uses on stdio.

use std::fmt;

use serde_json::{Value, json};

/// JSON-RPC "method not found".
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
/// ACP "authentication required".
pub(crate) const AUTH_REQUIRED: i64 = -32000;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RpcError {
    pub code: i64,
    pub message: String,
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (code {})", self.message, self.code)
    }
}

/// One message read from the agent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Incoming {
    /// The agent asks the client something and waits for a response.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    /// An answer to one of our requests (we only ever use numeric ids).
    Response {
        id: u64,
        result: Result<Value, RpcError>,
    },
}

/// Parses one line; `None` for anything that is not a JSON-RPC message.
pub(crate) fn parse_line(line: &str) -> Option<Incoming> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut value: Value = serde_json::from_str(line).ok()?;
    let object = value.as_object_mut()?;
    let id = object.remove("id").filter(|id| !id.is_null());
    let params = object.remove("params").unwrap_or(Value::Null);
    if let Some(method) = object.get("method").and_then(Value::as_str) {
        let method = method.to_owned();
        return Some(match id {
            Some(id) => Incoming::Request { id, method, params },
            None => Incoming::Notification { method, params },
        });
    }
    let id = id?.as_u64()?;
    if let Some(error) = object.get("error") {
        let error = RpcError {
            code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error")
                .to_owned(),
        };
        return Some(Incoming::Response { id, result: Err(error) });
    }
    let result = object.remove("result")?;
    Some(Incoming::Response { id, result: Ok(result) })
}

pub(crate) fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

pub(crate) fn notification(method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "method": method, "params": params }).to_string()
}

pub(crate) fn response(id: &Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

pub(crate) fn error_response(id: &Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_messages() {
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","id":3,"result":{"a":1}}"#),
            Some(Incoming::Response { id: 3, result: Ok(json!({"a":1})) })
        );
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","id":4,"error":{"code":-32000,"message":"no"}}"#),
            Some(Incoming::Response {
                id: 4,
                result: Err(RpcError { code: -32000, message: "no".into() })
            })
        );
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","id":"x","method":"fs/read_text_file","params":{}}"#),
            Some(Incoming::Request {
                id: json!("x"),
                method: "fs/read_text_file".into(),
                params: json!({})
            })
        );
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"x":1}}"#),
            Some(Incoming::Notification {
                method: "session/update".into(),
                params: json!({"x":1})
            })
        );
        // A null result is still a result.
        assert_eq!(
            parse_line(r#"{"jsonrpc":"2.0","id":5,"result":null}"#),
            Some(Incoming::Response { id: 5, result: Ok(Value::Null) })
        );
    }

    #[test]
    fn skips_garbage() {
        for line in
            ["", "   ", "{nope", "42", "[]", r#"{"jsonrpc":"2.0"}"#, r#"{"id":"s","result":1}"#]
        {
            assert_eq!(parse_line(line), None, "{line}");
        }
    }
}
