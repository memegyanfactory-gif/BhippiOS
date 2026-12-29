//! Translation between ACP payloads (protocol version 1) and Bhippi types.
//!
//! Shapes follow the `agent-client-protocol-schema` v1 types: camelCase
//! fields, `sessionUpdate` / `type` / `outcome` tags in snake_case.

use std::path::Path;

use bhippi_protocol::{
    AgentEvent, ApprovalDecision, FileChange, McpServerRef, ModelInfo, PermissionMode, PlanItem,
    PlanItemStatus, ToolKind,
};
use serde_json::{Value, json};

/// ACP `ToolKind` → ours.
pub(crate) fn tool_kind(kind: Option<&str>) -> ToolKind {
    tool_kind_titled(kind, None)
}

/// Like [`tool_kind`], also using the title: ACP has no MCP kind, so calls
/// of MCP tools (titled `mcp__server__tool`, `server/tool (MCP)` or naming
/// an MCP server) are recognised from it.
pub(crate) fn tool_kind_titled(kind: Option<&str>, title: Option<&str>) -> ToolKind {
    let title = title.unwrap_or_default().to_ascii_lowercase();
    if title.starts_with("mcp__") || title.contains("(mcp)") || title.starts_with("mcp:") {
        return ToolKind::Mcp;
    }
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
        "image" => Some(crate::tool_images::image_text(block)),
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

/// Unchanged lines shown before and after a change.
const DIFF_CONTEXT: usize = 2;

fn render_diff(diff: &Value) -> String {
    let path = diff.get("path").and_then(Value::as_str).unwrap_or("?");
    let mut out = format!("--- {path}\n+++ {path}");
    let text = |key: &str| diff.get(key).and_then(Value::as_str).unwrap_or_default();
    let (old, new): (Vec<&str>, Vec<&str>) =
        (text("oldText").lines().collect(), text("newText").lines().collect());
    // Some agents send the whole file for one changed line: only what is
    // between the same start and the same end was changed.
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut line = |mark: char, text: &str| {
        out.push('\n');
        out.push(mark);
        out.push_str(text);
    };
    old[start.saturating_sub(DIFF_CONTEXT)..start].iter().for_each(|l| line(' ', l));
    old[start..old.len() - end].iter().for_each(|l| line('-', l));
    new[start..new.len() - end].iter().for_each(|l| line('+', l));
    old[old.len() - end..].iter().take(DIFF_CONTEXT).for_each(|l| line(' ', l));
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
                    Some(PlanItem { content, status, active_form: None })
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
/// an agent accepts only when it advertises `mcpCapabilities.http`; otherwise
/// a server's stdio bridge is passed instead (every ACP agent takes stdio).
pub(crate) fn mcp_servers(servers: &[McpServerRef], http_supported: bool) -> Value {
    let stdio_entry = |server: &McpServerRef| {
        let stdio = server.stdio.as_ref()?;
        let env: Vec<Value> =
            stdio.env.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect();
        Some(json!({
            "name": server.name,
            "command": stdio.command,
            "args": stdio.args,
            "env": env,
        }))
    };
    if !http_supported {
        return Value::Array(servers.iter().filter_map(stdio_entry).collect());
    }
    Value::Array(
        servers
            .iter()
            .filter_map(|server| {
                // A command-only server (one the user added) has no URL.
                if server.url.is_empty() {
                    return stdio_entry(server);
                }
                let headers: Vec<Value> = server
                    .headers
                    .iter()
                    .map(|(name, value)| json!({ "name": name, "value": value }))
                    .collect();
                Some(
                    json!({ "type": "http", "name": server.name, "url": server.url, "headers": headers }),
                )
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

/// A setting's id, the mode it starts in, and the modes as (id, name).
pub(crate) type ModeOption = (String, String, Vec<(String, String)>);

/// The modes of an agent that offers them as a setting (OpenCode).
pub(crate) fn mode_option(result: &Value) -> Option<ModeOption> {
    let id = config_id(result, "mode")?;
    let options = result.get("configOptions")?.as_array()?;
    let option = options.iter().find(|o| o.get("id").and_then(Value::as_str) == Some(&*id))?;
    let start = option.get("currentValue").and_then(Value::as_str)?.to_owned();
    let text =
        |choice: &Value, key: &str| choice.get(key).and_then(Value::as_str).map(str::to_owned);
    let modes = select_choices(option)
        .into_iter()
        .filter_map(|c| Some((text(c, "value")?, text(c, "name").unwrap_or_default())))
        .collect();
    Some((id, start, modes))
}

/// The mode such an agent works in when it does not plan. A session that is
/// resumed says the mode it was left in, which may be planning.
pub(crate) fn working_mode(now: &str, modes: &[(String, String)]) -> String {
    let plan = find_mode(modes, PermissionMode::Plan);
    if plan.as_deref() != Some(now) {
        return now.to_owned();
    }
    let others = || modes.iter().map(|(id, _)| id).filter(|id| Some(*id) != plan.as_ref());
    others().find(|id| *id == "build").or_else(|| others().next()).map_or(now, |id| id).to_owned()
}

/// How a session lets the client switch its model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelSwitch {
    /// `session/set_config_option` with this config id (schema v1).
    ConfigOption(String),
    /// The older, unstable `session/set_model` (agents that list their models
    /// in `models.availableModels`, e.g. Gemini CLI).
    SetModel,
    /// The agent offers no model selection.
    None,
}

/// How to switch the model of a session set up with `result`: the `model`
/// config option when there is one, else `session/set_model` when the agent
/// listed its models the older way.
pub(crate) fn model_switch(result: &Value) -> ModelSwitch {
    if let Some(id) = config_id(result, "model") {
        ModelSwitch::ConfigOption(id)
    } else if !legacy_models(result).is_empty() {
        ModelSwitch::SetModel
    } else {
        ModelSwitch::None
    }
}

/// The session's reasoning-level config option: the one in the
/// `thought_level` category (the schema's reasoning-level selector), else a
/// select option named like one (`effort`, `reasoning_effort`, ...).
fn effort_option(result: &Value) -> Option<&Value> {
    let options = result.get("configOptions")?.as_array()?;
    let in_category =
        |o: &&Value| o.get("category").and_then(Value::as_str) == Some("thought_level");
    let named = |o: &&Value| {
        let is_select = o.get("type").and_then(Value::as_str) == Some("select");
        is_select
            && ["id", "name"].iter().filter_map(|f| o.get(*f).and_then(Value::as_str)).any(|n| {
                matches!(
                    normalize(n).as_str(),
                    "effort"
                        | "reasoningeffort"
                        | "reasoning"
                        | "thoughtlevel"
                        | "thinkinglevel"
                        | "thinkingeffort"
                )
            })
    };
    options.iter().find(in_category).or_else(|| options.iter().find(named))
}

/// The id of the session's reasoning-level config option, if any.
pub(crate) fn effort_config_id(result: &Value) -> Option<String> {
    effort_option(result).and_then(|o| o.get("id").and_then(Value::as_str)).map(str::to_owned)
}

/// The values the reasoning-level option offers and its current one (the
/// agent's default in a fresh session).
fn efforts(result: &Value) -> (Vec<String>, Option<String>) {
    let Some(option) = effort_option(result) else { return (Vec::new(), None) };
    let mut values: Vec<String> = Vec::new();
    for choice in select_choices(option) {
        if let Some(value) = non_empty(choice, "value")
            && !values.iter().any(|v| v == value)
        {
            values.push(value.to_owned());
        }
    }
    let current = option
        .get("currentValue")
        .and_then(Value::as_str)
        .filter(|c| values.iter().any(|v| v == c))
        .map(str::to_owned);
    (values, current)
}

fn config_id(result: &Value, category: &str) -> Option<String> {
    result
        .get("configOptions")?
        .as_array()?
        .iter()
        .find(|o| o.get("category").and_then(Value::as_str) == Some(category))
        .and_then(|o| o.get("id").and_then(Value::as_str))
        .map(str::to_owned)
}

/// A select option's choices, groups flattened: flat `options: [{value,
/// name, description?}]` or grouped `options: [{group, name, options: [...]}]`.
fn select_choices(option: &Value) -> Vec<&Value> {
    let choices = option.get("options").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    choices
        .iter()
        .flat_map(|choice| match choice.get("options") {
            // A group: its own options.
            Some(Value::Array(inner)) if choice.get("group").is_some() => inner.iter().collect(),
            _ => vec![choice],
        })
        .collect()
}

fn non_empty<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The models a session setup response offers. Schema v1 puts them in the
/// `model`-category select of `configOptions[]` (whose `currentValue` in a
/// fresh session is the agent's default); older agents (Gemini CLI) send
/// `models: {availableModels: [{modelId, name, description?}],
/// currentModelId}` instead, which is used when there is no such option.
/// Reasoning levels are one session-wide option in ACP, not per model: every
/// model gets that option's values, and its current value as the default.
pub(crate) fn models(result: &Value) -> Vec<ModelInfo> {
    let mut out = config_models(result);
    if out.is_empty() {
        out = legacy_models(result);
    }
    let (reasoning_efforts, default_effort) = efforts(result);
    for model in &mut out {
        model.reasoning_efforts.clone_from(&reasoning_efforts);
        model.default_effort.clone_from(&default_effort);
    }
    out
}

fn model_info(id: &str, choice: &Value, current: Option<&str>) -> ModelInfo {
    ModelInfo {
        id: id.to_owned(),
        display_name: non_empty(choice, "name").unwrap_or(id).to_owned(),
        description: non_empty(choice, "description").map(str::to_owned),
        is_default: current == Some(id),
        default_effort: None,
        reasoning_efforts: Vec::new(),
    }
}

fn config_models(result: &Value) -> Vec<ModelInfo> {
    let Some(option) = result.get("configOptions").and_then(Value::as_array).and_then(|options| {
        options.iter().find(|o| {
            o.get("category").and_then(Value::as_str) == Some("model")
                && o.get("type").and_then(Value::as_str) == Some("select")
        })
    }) else {
        return Vec::new();
    };
    let current = option.get("currentValue").and_then(Value::as_str);
    let mut out: Vec<ModelInfo> = Vec::new();
    for choice in select_choices(option) {
        let Some(id) = non_empty(choice, "value") else { continue };
        if !out.iter().any(|m| m.id == id) {
            out.push(model_info(id, choice, current));
        }
    }
    out
}

/// `models.availableModels` (the unstable `SessionModelState`).
fn legacy_models(result: &Value) -> Vec<ModelInfo> {
    let Some(state) = result.get("models").filter(|m| m.is_object()) else { return Vec::new() };
    let current = state.get("currentModelId").and_then(Value::as_str);
    let mut out: Vec<ModelInfo> = Vec::new();
    for choice in state.get("availableModels").and_then(Value::as_array).into_iter().flatten() {
        let Some(id) = non_empty(choice, "modelId") else { continue };
        if !out.iter().any(|m| m.id == id) {
            out.push(model_info(id, choice, current));
        }
    }
    out
}

/// The `authMethods` entry from `initialize` that needs no user action (a
/// token the CLI cached at its own sign-in, e.g. Grok Build's
/// `cached_token`), if the agent offers one.
pub(crate) fn cached_auth_method(init: &Value) -> Option<String> {
    init.get("authMethods")?
        .as_array()?
        .iter()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .find(|id| normalize(id).contains("cached"))
        .map(str::to_owned)
}

/// Lower-case ASCII letters and digits only, for loose name matching.
fn normalize(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// Agents name their modes freely; match ours by common ids and names.
pub(crate) fn find_mode(modes: &[(String, String)], mode: PermissionMode) -> Option<String> {
    let wanted: &[&str] = match mode {
        PermissionMode::Ask => &["default", "ask", "normal", "manual"],
        PermissionMode::Auto => &["auto", "agent", "smart"],
        PermissionMode::AutoEdit => &["acceptedits", "autoedit", "autoedits"],
        PermissionMode::Plan => &["plan"],
        PermissionMode::FullAuto => {
            &["bypasspermissions", "yolo", "fullauto", "alwaysapprove", "fullaccess"]
        }
    };
    wanted.iter().find_map(|want| {
        modes
            .iter()
            .find(|(id, name)| normalize(id) == *want || normalize(name) == *want)
            .map(|(id, _)| id.clone())
    })
}

/// `file://` URI for a local path (Windows drive and UNC paths included).
/// What OpenCode says of a compaction (seen with 2.6.7): `_meta` of a
/// `session_info_update` with `opencode/compaction`, whose `status` is
/// started, completed or failed.
pub(crate) fn compaction(update: &Value) -> Option<AgentEvent> {
    use bhippi_protocol::{CompactState, HarnessNotice};
    let told = update.get("_meta")?.get("opencode/compaction")?;
    let state = match told.get("status")?.as_str()? {
        "started" => {
            let text = Some("Compacting the conversation".to_owned());
            return Some(AgentEvent::Activity { text });
        }
        "completed" => {
            let trigger = told.get("reason").and_then(Value::as_str).map(str::to_owned);
            return Some(AgentEvent::Compacted { trigger });
        }
        "failed" => match told.pointer("/error/type").and_then(Value::as_str) {
            Some("compaction.unavailable") => CompactState::TooShort,
            _ => CompactState::NoSummary,
        },
        _ => return None,
    };
    Some(AgentEvent::Harness { notice: HarnessNotice::Compact { state } })
}

/// The commands of an `available_commands_update` (ACP schema:
/// `availableCommands: [{name, description, input?: {hint}}]`).
pub(crate) fn available_commands(update: &Value) -> Vec<bhippi_protocol::AgentCommand> {
    let Some(list) = update.get("availableCommands").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|c| {
            let name = c.get("name").and_then(Value::as_str)?.trim().trim_start_matches('/');
            let mut command = bhippi_protocol::AgentCommand::new(
                name,
                c.get("description").and_then(Value::as_str).unwrap_or_default().trim(),
            );
            command.argument_hint = c
                .pointer("/input/hint")
                .and_then(Value::as_str)
                .filter(|h| !h.trim().is_empty())
                .map(|h| h.trim().to_owned());
            bhippi_protocol::is_listed(&command).then_some(command)
        })
        .collect()
}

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
    fn a_compaction_is_told_from_start_to_end() {
        use bhippi_protocol::{CompactState, HarnessNotice};
        // As OpenCode 2.6.7 sends them.
        let told = |meta: Value| {
            compaction(&serde_json::json!({ "sessionUpdate": "session_info_update",
                "_meta": { "opencode/compaction": meta } }))
        };
        let failed = |kind: &str| {
            told(serde_json::json!({ "status": "failed", "reason": "manual",
                "error": { "type": kind, "message": "x" } }))
        };
        let notice = |state| Some(AgentEvent::Harness { notice: HarnessNotice::Compact { state } });
        assert!(matches!(
            told(serde_json::json!({ "status": "started", "reason": "manual" })),
            Some(AgentEvent::Activity { text: Some(_) })
        ));
        assert_eq!(
            told(serde_json::json!({ "status": "completed", "reason": "manual" })),
            Some(AgentEvent::Compacted { trigger: Some("manual".into()) })
        );
        assert_eq!(failed("compaction.failed"), notice(CompactState::NoSummary));
        assert_eq!(failed("compaction.unavailable"), notice(CompactState::TooShort));
        assert_eq!(compaction(&serde_json::json!({ "title": "A chat" })), None);
    }

    #[test]
    fn available_commands_become_agent_commands() {
        let update = serde_json::json!({
            "sessionUpdate": "available_commands_update",
            "availableCommands": [
                { "name": "compress", "description": "Compress the context" },
                { "name": "/memory", "description": "Edit memory", "input": { "hint": "add <text>" } },
                { "name": "", "description": "nameless" }
            ]
        });
        let commands = available_commands(&update);
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[1].name, "memory");
        assert_eq!(commands[1].argument_hint.as_deref(), Some("add <text>"));
        assert!(available_commands(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn mcp_servers_fall_back_to_stdio() {
        let servers = [McpServerRef {
            name: "bhippi".into(),
            url: "http://127.0.0.1:9/mcp/c".into(),
            headers: vec![("Authorization".into(), "Bearer t".into())],
            stdio: Some(bhippi_protocol::StdioServer {
                command: "bhippi.exe".into(),
                args: vec!["--mcp-bridge".into(), "http://127.0.0.1:9/mcp/c".into()],
                env: vec![("BHIPPI_MCP_TOKEN".into(), "t".into())],
            }),
        }];
        assert_eq!(
            mcp_servers(&servers, true),
            json!([{ "type": "http", "name": "bhippi", "url": "http://127.0.0.1:9/mcp/c",
                "headers": [{ "name": "Authorization", "value": "Bearer t" }] }])
        );
        assert_eq!(
            mcp_servers(&servers, false),
            json!([{ "name": "bhippi", "command": "bhippi.exe",
                "args": ["--mcp-bridge", "http://127.0.0.1:9/mcp/c"],
                "env": [{ "name": "BHIPPI_MCP_TOKEN", "value": "t" }] }])
        );
        let http_only = [McpServerRef { stdio: None, ..servers[0].clone() }];
        assert_eq!(mcp_servers(&http_only, false), json!([]));
        // A user's command-only server goes as stdio even when HTTP works.
        let command_only = [McpServerRef {
            name: "files".into(),
            url: String::new(),
            headers: Vec::new(),
            stdio: Some(bhippi_protocol::StdioServer {
                command: "npx".into(),
                args: vec!["-y".into(), "server-files".into()],
                env: Vec::new(),
            }),
        }];
        assert_eq!(
            mcp_servers(&command_only, true),
            json!([{ "name": "files", "command": "npx", "args": ["-y", "server-files"], "env": [] }])
        );
    }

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

        // OpenCode offers its modes as a setting.
        let setup = json!({ "sessionId": "s", "configOptions": [{
            "id": "mode", "name": "Session Mode", "category": "mode", "type": "select",
            "currentValue": "build",
            "options": [{ "value": "build", "name": "Build" }, { "value": "plan", "name": "Plan" }],
        }]});
        let (id, start, modes) = mode_option(&setup).unwrap();
        assert_eq!((&*id, &*start), ("mode", "build"));
        assert_eq!(find_mode(&modes, PermissionMode::Plan).as_deref(), Some("plan"));
        assert_eq!(mode_option(&json!({ "sessionId": "s" })), None);
        // Resumed after a turn that planned: there is a way out of it.
        assert_eq!(working_mode("plan", &modes), "build");
        assert_eq!(working_mode("build", &modes), "build");
        assert_eq!(working_mode("plan", &modes[1..]), "plan");
    }

    #[test]
    fn a_diff_is_only_what_changed() {
        let all = "a\r\nb\r\nc\r\nold\r\nd\r\ne\r\nf";
        let diff = json!({ "path": "x", "oldText": all, "newText": "a\nb\nc\nnew\nd\ne\nf" });
        assert_eq!(render_diff(&diff), "--- x\n+++ x\n b\n c\n-old\n+new\n d\n e");
        let new = json!({ "path": "x", "newText": "a\nb" });
        assert_eq!(render_diff(&new), "--- x\n+++ x\n+a\n+b");
        let grown = json!({ "path": "x", "oldText": "a\na", "newText": "a\na\na" });
        assert_eq!(render_diff(&grown), "--- x\n+++ x\n a\n a\n+a");
    }

    #[test]
    fn models_come_from_the_model_config_option() {
        // Schema v1 `NewSessionResponse` with a flat and a grouped select.
        let flat = json!({
            "sessionId": "s",
            "configOptions": [
                { "id": "effort", "name": "Thinking", "category": "thought_level", "type": "select",
                  "currentValue": "high", "options": [{ "value": "high", "name": "High" }] },
                { "id": "model", "name": "Model", "category": "model", "type": "select",
                  "currentValue": "b",
                  "options": [
                    { "value": "a", "name": "Model A", "description": "Fast" },
                    { "value": "b", "name": "Model B" },
                    { "value": "c", "name": "" },
                    { "name": "no value" }
                  ] }
            ]
        });
        assert_eq!(
            models(&flat),
            [
                ModelInfo {
                    id: "a".into(),
                    display_name: "Model A".into(),
                    description: Some("Fast".into()),
                    is_default: false,
                    default_effort: Some("high".into()),
                    reasoning_efforts: vec!["high".into()],
                },
                ModelInfo {
                    id: "b".into(),
                    display_name: "Model B".into(),
                    description: None,
                    is_default: true,
                    default_effort: Some("high".into()),
                    reasoning_efforts: vec!["high".into()],
                },
                ModelInfo {
                    id: "c".into(),
                    display_name: "c".into(),
                    description: None,
                    is_default: false,
                    default_effort: Some("high".into()),
                    reasoning_efforts: vec!["high".into()],
                },
            ]
        );
        let grouped = json!({
            "sessionId": "s",
            "configOptions": [{ "id": "m", "name": "Model", "category": "model", "type": "select",
                "currentValue": "y",
                "options": [
                    { "group": "one", "name": "One", "options": [{ "value": "x", "name": "X" }] },
                    { "group": "two", "name": "Two", "options": [{ "value": "y", "name": "Y" }, { "value": "x", "name": "X again" }] }
                ] }]
        });
        assert_eq!(effort_config_id(&flat).as_deref(), Some("effort"));
        assert_eq!(model_switch(&flat), ModelSwitch::ConfigOption("model".into()));
        assert_eq!(effort_config_id(&grouped), None);
        let got = models(&grouped);
        assert_eq!(got.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["x", "y"]);
        assert!(got[1].is_default && !got[0].is_default);
        assert!(models(&json!({ "sessionId": "s" })).is_empty());
        assert!(
            models(&json!({ "configOptions": [{ "id": "m", "name": "M", "category": "model",
                "type": "boolean", "currentValue": true }] }))
            .is_empty()
        );
        assert!(got.iter().all(|m| m.reasoning_efforts.is_empty() && m.default_effort.is_none()));
    }

    #[test]
    fn older_agents_list_models_in_session_model_state() {
        // Gemini CLI style: `models` instead of a `model` config option, and
        // a reasoning option found by its name rather than its category.
        let result = json!({
            "sessionId": "s",
            "models": {
                "currentModelId": "gemini-pro",
                "availableModels": [
                    { "modelId": "gemini-pro", "name": "Pro", "description": "Smart" },
                    { "modelId": "gemini-flash", "name": "" },
                    { "name": "no id" }
                ]
            },
            "configOptions": [
                { "id": "reasoning_effort", "name": "Reasoning effort", "type": "select",
                  "currentValue": "low",
                  "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }] }
            ]
        });
        let got = models(&result);
        assert_eq!(
            got,
            [
                ModelInfo {
                    id: "gemini-pro".into(),
                    display_name: "Pro".into(),
                    description: Some("Smart".into()),
                    is_default: true,
                    default_effort: Some("low".into()),
                    reasoning_efforts: vec!["low".into(), "high".into()],
                },
                ModelInfo {
                    id: "gemini-flash".into(),
                    display_name: "gemini-flash".into(),
                    description: None,
                    is_default: false,
                    default_effort: Some("low".into()),
                    reasoning_efforts: vec!["low".into(), "high".into()],
                },
            ]
        );
        assert_eq!(model_switch(&result), ModelSwitch::SetModel);
        assert_eq!(effort_config_id(&result).as_deref(), Some("reasoning_effort"));
        assert_eq!(model_switch(&json!({ "sessionId": "s" })), ModelSwitch::None);
        // A `model` config option wins over the older list.
        let both = json!({
            "models": { "currentModelId": "old", "availableModels": [{ "modelId": "old", "name": "Old" }] },
            "configOptions": [{ "id": "m", "category": "model", "type": "select", "currentValue": "new",
                "options": [{ "value": "new", "name": "New" }] }]
        });
        assert_eq!(models(&both).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["new"]);
        assert_eq!(model_switch(&both), ModelSwitch::ConfigOption("m".into()));
    }

    #[test]
    fn picks_only_a_cached_auth_method() {
        let grok = json!({ "authMethods": [
            { "id": "xai.api_key", "name": "API key" },
            { "id": "cached_token", "name": "Cached token" }
        ] });
        assert_eq!(cached_auth_method(&grok).as_deref(), Some("cached_token"));
        let interactive =
            json!({ "authMethods": [{ "id": "oauth-personal" }, { "id": "terminal" }] });
        assert_eq!(cached_auth_method(&interactive), None);
        assert_eq!(cached_auth_method(&json!({ "authMethods": [] })), None);
        assert_eq!(cached_auth_method(&json!({})), None);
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
