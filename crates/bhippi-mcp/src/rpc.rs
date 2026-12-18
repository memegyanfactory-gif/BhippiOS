//! MCP over JSON-RPC 2.0: `initialize`, `ping`, `tools/list`, `tools/call`.
//! Pure message handling; the transport lives in [`crate::http`].

use serde_json::{Value, json};

/// Protocol versions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// The server's own line; each tool set adds its part for the caller.
const INSTRUCTIONS: &str =
    "Bhippi OS tools. handoff_create: hand your work to a new chat when the user asks.";

/// The `initialize` instructions for `caller`: the server's own line, then
/// what the tool sets add for this caller.
pub fn server_instructions(tools: &dyn ToolSet, caller: &Caller) -> String {
    match tools.instructions(caller) {
        Some(more) => format!("{INSTRUCTIONS}\n\n{more}"),
        None => INSTRUCTIONS.to_string(),
    }
}

/// A `tools/list` entry. `required` is left out when empty: every byte here
/// goes with every model request.
pub fn tool_def(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    json!({ "name": name, "description": description, "inputSchema": schema })
}

/// Who is calling: the chat (from the request path) and its display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub chat_id: Option<String>,
    /// The chat's planet name ("Saturn"), or "Agent" when unknown.
    pub name: String,
}

impl Caller {
    pub fn anonymous() -> Self {
        Self { chat_id: None, name: "Agent".into() }
    }
}

/// A tool call's result: MCP content blocks.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub content: Vec<Value>,
    pub is_error: bool,
}

impl ToolOutput {
    pub fn text(text: impl Into<String>) -> Self {
        Self { content: vec![json!({ "type": "text", "text": text.into() })], is_error: false }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self { is_error: true, ..Self::text(text) }
    }

    pub fn to_json(&self) -> Value {
        json!({ "content": self.content, "isError": self.is_error })
    }
}

/// A set of tools the server offers.
pub trait ToolSet: Send + Sync {
    /// Tool definitions for `tools/list` (`name`, `description`, `inputSchema`).
    fn list(&self, caller: &Caller) -> Vec<Value>;
    /// Runs a tool. `None` when there is no tool by that name.
    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput>;
    /// The declared input schema of tool `name` for this caller, used to
    /// repair and check its arguments ([`crate::lenient`]). By default it is
    /// looked up in [`ToolSet::list`]; `None` leaves the arguments untouched.
    fn schema(&self, caller: &Caller, name: &str) -> Option<Value> {
        self.list(caller)
            .into_iter()
            .find(|t| t["name"] == name)
            .and_then(|mut t| t.get_mut("inputSchema").map(Value::take))
    }
    /// More server instructions for this caller (e.g. the Orchestrator's role).
    fn instructions(&self, caller: &Caller) -> Option<String> {
        let _ = caller;
        None
    }
    /// Tools this set answers for the caller but leaves out of [`list`](Self::list)
    /// because they are not relevant to it now; they are reached through
    /// `more_tools` (harness plan H4.1).
    fn unlisted(&self, caller: &Caller) -> Vec<Value> {
        let _ = caller;
        Vec::new()
    }
}

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;

pub fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Handles one JSON-RPC message (or a batch). `None` when nothing is owed
/// back: notifications and responses from the client.
pub fn handle(tools: &dyn ToolSet, caller: &Caller, message: &Value) -> Option<Value> {
    if let Value::Array(batch) = message {
        if batch.is_empty() {
            return Some(error_response(Value::Null, INVALID_REQUEST, "empty batch"));
        }
        let replies: Vec<Value> = batch.iter().filter_map(|m| handle(tools, caller, m)).collect();
        return (!replies.is_empty()).then_some(Value::Array(replies));
    }
    let Some(object) = message.as_object() else {
        return Some(error_response(Value::Null, INVALID_REQUEST, "expected a JSON-RPC object"));
    };
    let id = object.get("id").cloned();
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        // A response to something we never sent, or garbage with an id.
        return match id {
            Some(id) if !object.contains_key("result") && !object.contains_key("error") => {
                Some(error_response(id, INVALID_REQUEST, "missing method"))
            }
            _ => None,
        };
    };
    // Notifications ("notifications/initialized", "notifications/cancelled", …) get no reply.
    let id = id?;
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
            let version =
                PROTOCOL_VERSIONS.iter().find(|v| **v == asked).unwrap_or(&PROTOCOL_VERSIONS[0]);
            json!({
                "protocolVersion": version,
                // Truthful (harness plan H4.4): this server never sends
                // `notifications/tools/list_changed` (no SSE stream in
                // `http.rs`). A client reads the list once per session; a
                // tool that is switched on later is reached through
                // `more_tools`, and the next session lists it.
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": {
                    "name": crate::SERVER_NAME,
                    "title": "Bhippi OS",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "instructions": server_instructions(tools, caller),
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools.list(caller) }),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error_response(id, INVALID_PARAMS, "tools/call needs a tool name"));
            };
            let mut args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if args.is_null() {
                args = json!({});
            }
            // Lenient arguments (H1.5): repair what the schema allows, then
            // name every field that still does not fit.
            if let Some(schema) = tools.schema(caller, name) {
                match crate::lenient::prepare(name, &schema, args) {
                    Ok(repaired) => args = repaired,
                    Err(problems) => {
                        let result = ToolOutput::error(problems).to_json();
                        return Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
                    }
                }
            }
            match tools.call(caller, name, &args) {
                Some(output) => output.to_json(),
                None => {
                    return Some(error_response(
                        id,
                        INVALID_PARAMS,
                        &format!("unknown tool {name}"),
                    ));
                }
            }
        }
        "resources/list" => json!({ "resources": [] }),
        "resources/templates/list" => json!({ "resourceTemplates": [] }),
        "prompts/list" => json!({ "prompts": [] }),
        _ => return Some(error_response(id, METHOD_NOT_FOUND, &format!("no method {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;

    impl ToolSet for Echo {
        fn list(&self, _: &Caller) -> Vec<Value> {
            vec![
                json!({ "name": "echo", "description": "Echoes", "inputSchema": { "type": "object" } }),
                tool_def(
                    "repeat",
                    "Repeats text",
                    json!({
                        "text": { "type": "string" },
                        "times": { "type": "integer" },
                        "shout": { "type": "boolean" },
                        "style": { "type": "string", "enum": ["plain", "Fancy"] }
                    }),
                    &["text", "times"],
                ),
            ]
        }

        fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
            match name {
                "echo" => Some(ToolOutput::text(format!("{}: {}", caller.name, args["text"]))),
                "repeat" => {
                    // Reads its arguments strictly, as the real tools do.
                    let Some(times) = args["times"].as_u64() else {
                        return Some(ToolOutput::error("times must be an integer"));
                    };
                    let text = args["text"].as_str().unwrap_or_default();
                    let mut out = text.repeat(usize::try_from(times).unwrap_or(0));
                    if args["shout"].as_bool() == Some(true) {
                        out = out.to_uppercase();
                    }
                    if let Some(style) = args["style"].as_str() {
                        out = format!("{out} ({style})");
                    }
                    Some(ToolOutput::text(out))
                }
                _ => None,
            }
        }
    }

    fn call(message: Value) -> Option<Value> {
        let caller = Caller { chat_id: Some("c1".into()), name: "Saturn".into() };
        handle(&Echo, &caller, &message)
    }

    #[test]
    fn initialize_negotiates_the_version() {
        let reply = call(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "t" } } }))
        .unwrap();
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(reply["result"]["serverInfo"]["name"], "bhippi");
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        let newer = call(json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize",
            "params": { "protocolVersion": "2099-01-01" } }))
        .unwrap();
        assert_eq!(newer["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_and_responses_get_no_reply() {
        assert_eq!(call(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })), None);
        assert_eq!(call(json!({ "jsonrpc": "2.0", "id": 5, "result": {} })), None);
    }

    #[test]
    fn tools_list_and_call() {
        let list = call(json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/list" })).unwrap();
        assert_eq!(list["id"], "a");
        assert_eq!(list["result"]["tools"][0]["name"], "echo");

        let reply = call(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": { "name": "echo", "arguments": { "text": "hi" } } }))
        .unwrap();
        assert_eq!(reply["result"]["content"][0]["text"], "Saturn: \"hi\"");
        assert_eq!(reply["result"]["isError"], false);

        let unknown = call(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "nope" } }))
        .unwrap();
        assert_eq!(unknown["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn stringified_number_and_bool_arguments_work_through_tools_call() {
        let reply = call(json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": { "name": "repeat",
                "arguments": { "text": "ab", "times": "3", "shout": "TRUE", "style": " fancy" } } }))
        .unwrap();
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        assert_eq!(reply["result"]["content"][0]["text"], "ABABAB (Fancy)");
        // Arguments sent as a JSON string with a trailing comma also work.
        let reply = call(json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "repeat", "arguments": "{\"text\": \"x\", \"times\": 2,}" } }))
        .unwrap();
        assert_eq!(reply["result"]["content"][0]["text"], "xx");
    }

    #[test]
    fn arguments_that_still_do_not_fit_name_the_field_through_tools_call() {
        let reply = call(json!({ "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "repeat",
                "arguments": { "times": "lots", "style": "bold", "extra": 1 } } }))
        .unwrap();
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("`times`: expected integer, got string \"lots\""), "{text}");
        assert!(text.contains("`text`: required field is missing"), "{text}");
        assert!(
            text.contains("`style`: \"bold\" is not allowed; allowed values: \"plain\", \"Fancy\""),
            "{text}"
        );
        // Schema-less tools are untouched.
        let echo = call(json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "echo", "arguments": { "text": 5 } } }))
        .unwrap();
        assert_eq!(echo["result"]["content"][0]["text"], "Saturn: 5");
    }

    #[test]
    fn errors_and_batches() {
        let missing = call(json!({ "jsonrpc": "2.0", "id": 9, "method": "nope/nope" })).unwrap();
        assert_eq!(missing["error"]["code"], METHOD_NOT_FOUND);
        assert_eq!(call(json!(42)).unwrap()["error"]["code"], INVALID_REQUEST);
        let batch = call(json!([
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            { "jsonrpc": "2.0", "method": "notifications/initialized" }
        ]))
        .unwrap();
        assert_eq!(batch.as_array().map(Vec::len), Some(1));
        assert_eq!(batch[0]["result"], json!({}));
    }
}
