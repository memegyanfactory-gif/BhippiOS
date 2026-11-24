//! Translation between ACP payloads (protocol version 1) and Bhippi types.
//!
//! Shapes follow the `agent-client-protocol-schema` v1 types: camelCase
//! fields, `sessionUpdate` / `type` / `outcome` tags in snake_case.

use std::path::Path;

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, FileChange, McpServerRef, PermissionMode, PlanItem,
    PlanItemStatus, ToolKind,
};
use serde_json::{Value, json};

/// ACP `ToolKind` → ours.
pub(crate) fn tool_kind(kind: Option<&str>) -> ToolKind {
    match kind {
        Some("read") => ToolKind::Read,
        Some("edit" | "delete" | "move") => ToolKind::Edit,
        Some("search") => ToolKind::Search,
        Some("execute") => ToolKind::Bash,
        Some("fetch") => ToolKind::Web,
        _ => ToolKind::Other,
    }
}

/// Text of a `ContentBlock`; links and media become short placeholders.
pub(crate) fn block_text(block: &Value) -> Option<String> {
    match block.get("type").and_then(Value::as_str)? {
        "text" => block.get("text").and_then(Value::as_str).map(str::to_owned),
        "resource_link" => {
            let uri = block.get("uri").and_then(Value::as_str)?;
            let name = block.get("name").and_then(Value::as_str).unwrap_or(uri);
            Some(format!("[{name}]({uri})"))
        }
        "resource" => {
            let resource = block.get("resource")?;
            resource
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| resource.get("uri").and_then(Value::as_str).map(|u| format!("[{u}]")))
        }
        "image" => Some("[image]".to_owned()),
        "audio" => Some("[audio]".to_owned()),
        _ => None,
    }
}

/// Renders a tool call's `content` array (content blocks, diffs, terminals).
pub(crate) fn tool_content_text(content: &Value) -> Option<String> {
    let parts: Vec<String> = content
        .as_array()?
        .iter()
        .filter_map(|item| match item.get("type").and_then(Value::as_str)? {
            "content" => block_text(item.get("content")?),
            "diff" => Some(render_diff(item)),
            "terminal" => {
                let id = item.get("terminalId").and_then(Value::as_str).unwrap_or("?");
                Some(format!("[terminal {id}]"))
            }
            _ => None,
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn render_diff(diff: &Value) -> String {
    let path = diff.get("path").and_then(Value::as_str).unwrap_or("?");
    let mut out = format!("--- {path}\n+++ {path}");
    if let Some(old) = diff.get("oldText").and_then(Value::as_str) {
        for line in old.lines() {
            out.push_str("\n-");
            out.push_str(line);
        }
    }
    for line in diff.get("newText").and_then(Value::as_str).unwrap_or_default().lines() {
        out.push_str("\n+");
        out.push_str(line);
    }
    out
}

/// Files a tool call's diffs touch: no `oldText` means the file is new.
pub(crate) fn diff_changes(content: &Value) -> Vec<(String, FileChange)> {
    content
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("type").and_then(Value::as_str) == Some("diff"))
                .filter_map(|diff| {
                    let path = diff.get("path").and_then(Value::as_str)?.to_owned();
                    let change = match diff.get("oldText") {
                        None | Some(Value::Null) => FileChange::Created,
                        Some(_) => FileChange::Modified,
                    };
                    Some((path, change))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A `plan` update's `entries` (priority has no equivalent and is dropped).
pub(crate) fn plan_items(entries: &Value) -> Vec<PlanItem> {
    entries
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let content = entry.get("content").and_then(Value::as_str)?.to_owned();
                    let status = match entry.get("status").and_then(Value::as_str) {
                        Some("in_progress") => PlanItemStatus::InProgress,
                        Some("completed") => PlanItemStatus::Completed,
                        _ => PlanItemStatus::Pending,
                    };
                    Some(PlanItem { content, status })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Compact JSON for tool input/output; `None` when absent.
pub(crate) fn compact_json(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// `usage_update` session update: context window and, in USD only, cost.
pub(crate) fn usage_from_update(update: &Value) -> Option<AgentEvent> {
    let context_used = update.get("used").and_then(Value::as_u64);
    let context_limit = update.get("size").and_then(Value::as_u64);
    let cost = update.get("cost");
    let cost_usd = cost
        .filter(|c| c.get("currency").and_then(Value::as_str) == Some("USD"))
        .and_then(|c| c.get("amount"))
        .and_then(Value::as_f64);
    if context_used.is_none() && context_limit.is_none() && cost_usd.is_none() {
        return None;
    }
    Some(AgentEvent::Usage {
        input_tokens: None,
        output_tokens: None,
        cache_tokens: None,
        cost_usd,
        context_used,
        context_limit,
    })
}

/// Turn usage on a `session/prompt` response (unstable in the v1 schema).
pub(crate) fn usage_from_prompt(result: &Value) -> Option<AgentEvent> {
    let usage = result.get("usage").filter(|u| u.is_object())?;
    let field = |name: &str| usage.get(name).and_then(Value::as_u64);
    let input_tokens = field("inputTokens");
    let output_tokens = field("outputTokens");
    let cache_tokens = match (field("cachedReadTokens"), field("cachedWriteTokens")) {
        (None, None) => None,
        (read, write) => Some(read.unwrap_or(0) + write.unwrap_or(0)),
    };
    if input_tokens.is_none() && output_tokens.is_none() && cache_tokens.is_none() {
        return None;
    }
    Some(AgentEvent::Usage {
        input_tokens,
        output_tokens,
        cache_tokens,
        cost_usd: None,
        context_used: None,
        context_limit: None,
    })
}

/// `mcpServers` for `session/new` / `session/load`. Our servers are HTTP, which
/// an agent accepts only when it advertises `mcpCapabilities.http`.
pub(crate) fn mcp_servers(servers: &[McpServerRef], http_supported: bool) -> Value {
    if !http_supported {
        return json!([]);
    }
    Value::Array(
        servers
            .iter()
            .map(|server| {
                let headers: Vec<Value> = server
                    .headers
                    .iter()
                    .map(|(name, value)| json!({ "name": name, "value": value }))
                    .collect();
                json!({ "type": "http", "name": server.name, "url": server.url, "headers": headers })
            })
            .collect(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PermissionChoice {
    pub option_id: String,
    pub kind: String,
}

pub(crate) fn permission_options(options: &Value) -> Vec<PermissionChoice> {
    options
        .as_array()
        .map(|options| {
            options
                .iter()
                .filter_map(|o| {
                    Some(PermissionChoice {
                        option_id: o.get("optionId").and_then(Value::as_str)?.to_owned(),
                        kind: o.get("kind").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The offered option that best matches `decision`, preferring the exact kind.
pub(crate) fn pick_option(
    options: &[PermissionChoice],
    decision: ApprovalDecision,
) -> Option<&PermissionChoice> {
    let preference: &[&str] = match decision {
        ApprovalDecision::AllowOnce => &["allow_once", "allow_always"],
        ApprovalDecision::AllowAlways => &["allow_always", "allow_once"],
        ApprovalDecision::Deny => &["reject_once", "reject_always"],
    };
    preference.iter().find_map(|kind| options.iter().find(|o| o.kind == *kind))
}

pub(crate) fn selected_outcome(option_id: &str) -> Value {
    json!({ "outcome": { "outcome": "selected", "optionId": option_id } })
}

pub(crate) fn cancelled_outcome() -> Value {
    json!({ "outcome": { "outcome": "cancelled" } })
}

/// `modes.availableModes` from a session setup response, as (id, name).
pub(crate) fn session_modes(result: &Value) -> Vec<(String, String)> {
    result
        .pointer("/modes/availableModes")
        .and_then(Value::as_array)
        .map(|modes| {
            modes
                .iter()
                .filter_map(|m| {
                    let id = m.get("id").and_then(Value::as_str)?.to_owned();
                    let name = m.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                    Some((id, name))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The id of the session config option in the `model` category, if any.
pub(crate) fn model_config_id(result: &Value) -> Option<String> {
    result
        .get("configOptions")?
        .as_array()?
        .iter()
        .find(|o| o.get("category").and_then(Value::as_str) == Some("model"))
        .and_then(|o| o.get("id").and_then(Value::as_str))
        .map(str::to_owned)
}

/// Agents name their modes freely; match ours by common ids and names.
pub(crate) fn find_mode(modes: &[(String, String)], mode: PermissionMode) -> Option<String> {
    let wanted: &[&str] = match mode {
        PermissionMode::Ask => &["default", "ask", "normal"],
        PermissionMode::AutoEdit => &["acceptedits", "autoedit", "autoedits"],
        PermissionMode::Plan => &["plan"],
        PermissionMode::FullAuto => {
            &["bypasspermissions", "yolo", "fullauto", "alwaysapprove", "fullaccess"]
        }
    };
    let normalize = |s: &str| -> String {
        s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
    };
    wanted.iter().find_map(|want| {
        modes
            .iter()
            .find(|(id, name)| normalize(id) == *want || normalize(name) == *want)
            .map(|(id, _)| id.clone())
    })
}

/// `file://` URI for a local path (Windows drive and UNC paths included).
pub(crate) fn file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut encoded = String::with_capacity(raw.len() + 8);
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    if encoded.starts_with("//") {
        format!("file:{encoded}")
    } else if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_tool_kinds() {
        assert_eq!(tool_kind(Some("read")), ToolKind::Read);
        for kind in ["edit", "delete", "move"] {
            assert_eq!(tool_kind(Some(kind)), ToolKind::Edit);
        }
        assert_eq!(tool_kind(Some("search")), ToolKind::Search);
        assert_eq!(tool_kind(Some("execute")), ToolKind::Bash);
        assert_eq!(tool_kind(Some("fetch")), ToolKind::Web);
        assert_eq!(tool_kind(Some("think")), ToolKind::Other);
        assert_eq!(tool_kind(None), ToolKind::Other);
    }

    #[test]
    fn picks_permission_options_by_kind() {
        let options = permission_options(&json!([
            { "optionId": "a", "name": "Allow", "kind": "allow_once" },
            { "optionId": "r", "name": "Reject", "kind": "reject_always" }
        ]));
        let pick = |d| pick_option(&options, d).map(|o| o.option_id.as_str());
        assert_eq!(pick(ApprovalDecision::AllowOnce), Some("a"));
        assert_eq!(pick(ApprovalDecision::AllowAlways), Some("a"));
        assert_eq!(pick(ApprovalDecision::Deny), Some("r"));
        assert_eq!(pick_option(&[], ApprovalDecision::Deny), None);
    }

    #[test]
    fn finds_modes_by_loose_names() {
        let modes = vec![
            ("default".to_owned(), "Default".to_owned()),
            ("acceptEdits".to_owned(), "Accept Edits".to_owned()),
            ("bypassPermissions".to_owned(), "Bypass".to_owned()),
        ];
        assert_eq!(find_mode(&modes, PermissionMode::AutoEdit).as_deref(), Some("acceptEdits"));
        assert_eq!(
            find_mode(&modes, PermissionMode::FullAuto).as_deref(),
            Some("bypassPermissions")
        );
        assert_eq!(find_mode(&modes, PermissionMode::Plan), None);
    }

    #[test]
    fn file_uris() {
        assert_eq!(file_uri(Path::new(r"C:\My Code\a.rs")), "file:///C:/My%20Code/a.rs");
        assert_eq!(file_uri(Path::new("/home/u/a b")), "file:///home/u/a%20b");
        assert_eq!(file_uri(Path::new(r"\\server\share\x")), "file://server/share/x");
    }

    #[test]
    fn usage_is_never_invented() {
        assert_eq!(usage_from_update(&json!({})), None);
        assert_eq!(usage_from_prompt(&json!({ "stopReason": "end_turn" })), None);
        assert_eq!(
            usage_from_update(
                &json!({ "used": 5, "size": 10, "cost": { "amount": 1.5, "currency": "EUR" } })
            ),
            Some(AgentEvent::Usage {
                input_tokens: None,
                output_tokens: None,
                cache_tokens: None,
                cost_usd: None,
                context_used: Some(5),
                context_limit: Some(10),
            })
        );
    }

    #[test]
    fn renders_tool_content() {
        let content = json!([
            { "type": "content", "content": { "type": "text", "text": "hi" } },
            { "type": "diff", "path": "/a.txt", "newText": "x" },
            { "type": "terminal", "terminalId": "t1" }
        ]);
        assert_eq!(
            tool_content_text(&content).as_deref(),
            Some("hi\n--- /a.txt\n+++ /a.txt\n+x\n[terminal t1]")
        );
        assert_eq!(diff_changes(&content), vec![("/a.txt".to_owned(), FileChange::Created)]);
        assert_eq!(tool_content_text(&json!([])), None);
    }
}
