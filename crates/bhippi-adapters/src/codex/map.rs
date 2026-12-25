//! Pure translation helpers between the Codex app-server protocol (v2) and
//! Bhippi types. No I/O here, so everything is unit-testable.
//!
//! Shapes were checked against the TypeScript / JSON Schema bundle that
//! `codex app-server generate-ts` / `generate-json-schema` print for
//! codex-cli 0.172.0, and against its live answers with no account signed in.
//! Where a mapping is a judgement rather than a verified fact, the comment
//! says "inferred".

use bhippi_protocol::{
    ExhaustedReason, FileChange, LimitWindow, McpServerRef, ModelInfo, PermissionMode, PlanItem,
    PlanItemStatus, Question, QuestionAnswer, QuestionOption, UserInput, plan_display,
    window_label_for_minutes,
};
use serde_json::{Map, Value, json};

/// `clientInfo.name`; Codex records it as the thread's `originator`.
pub(crate) const CLIENT_NAME: &str = "bhippi";

pub(crate) fn initialize_params() -> Value {
    json!({
        "clientInfo": {
            "name": CLIENT_NAME,
            "title": "Bhippi OS",
            "version": env!("CARGO_PKG_VERSION")
        },
        // Stable API only: no experimental methods or `humanCommand` approvals.
        "capabilities": { "experimentalApi": false, "requestAttestation": false }
    })
}

/// One page of `model/list` (`ModelListResponse`: `data: Model[]`,
/// `nextCursor?`). Verified `Model` fields: `id`, `model` (the slug
/// `thread/start` / `turn/start` take; equal to `id` in every entry 0.172.0
/// returned), `displayName`, `description`, `hidden`, `isDefault`,
/// `supportedReasoningEfforts: [{reasoningEffort, description}]`. Hidden
/// models are skipped (they are only listed with `includeHidden`).
pub(crate) fn model_page(response: &Value) -> (Vec<ModelInfo>, Option<String>) {
    let models = response
        .get("data")
        .and_then(Value::as_array)
        .map(|data| {
            data.iter()
                .filter(|m| m.get("hidden").and_then(Value::as_bool) != Some(true))
                .filter_map(|m| {
                    let text = |k: &str| m.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
                    let id = text("model").or_else(|| text("id"))?;
                    Some(ModelInfo {
                        id: id.to_owned(),
                        display_name: text("displayName").unwrap_or(id).to_owned(),
                        description: text("description").map(str::to_owned),
                        is_default: m.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                        default_effort: text("defaultReasoningEffort").map(str::to_owned),
                        reasoning_efforts: m
                            .get("supportedReasoningEfforts")
                            .and_then(Value::as_array)
                            .map(|efforts| {
                                efforts
                                    .iter()
                                    .filter_map(|e| {
                                        e.get("reasoningEffort").and_then(Value::as_str)
                                    })
                                    .map(str::to_owned)
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let next = response
        .get("nextCursor")
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    (models, next)
}

/// `AskForApproval` and `SandboxMode` (both verified enums) for a mode.
///
/// Codex auto-applies edits inside the workspace under `on-request` +
/// `workspace-write` (its own "Auto" preset; verified in `core/src/safety.rs`:
/// only `untrusted` always asks before a patch). So:
/// - Ask → `untrusted` + `workspace-write`: every edit and every command
///   outside Codex's known-safe list is asked.
/// - AutoEdit → `on-request` + `workspace-write`: edits inside the workspace
///   and sandboxed commands run; leaving the sandbox is asked.
/// - Plan → `on-request` + `read-only`: nothing is written without asking.
/// - FullAuto → `never` + `danger-full-access` (only because the user chose it).
///
/// On Windows the server downgrades `workspace-write` to `readOnly` until the
/// Windows sandbox is set up (observed: `windowsSandbox/readiness` →
/// `notConfigured`), which makes it ask more, never less.
pub(crate) fn approval_and_sandbox(mode: PermissionMode) -> (&'static str, &'static str) {
    match mode {
        PermissionMode::Ask => ("untrusted", "workspace-write"),
        // Codex asks when its own judgement says so.
        PermissionMode::Auto => ("on-request", "workspace-write"),
        PermissionMode::AutoEdit => ("on-request", "workspace-write"),
        PermissionMode::Plan => ("on-request", "read-only"),
        PermissionMode::FullAuto => ("never", "danger-full-access"),
    }
}

/// The tagged `SandboxPolicy` object `turn/start` takes (it does not accept
/// the `SandboxMode` string). Every field listed is required by the schema.
pub(crate) fn sandbox_policy(mode: PermissionMode) -> Value {
    match approval_and_sandbox(mode).1 {
        "danger-full-access" => json!({ "type": "dangerFullAccess" }),
        "read-only" => json!({ "type": "readOnly", "networkAccess": false }),
        _ => json!({
            "type": "workspaceWrite",
            "writableRoots": [],
            "networkAccess": false,
            "excludeTmpdirEnvVar": false,
            "excludeSlashTmp": false
        }),
    }
}

/// How long Codex waits for one call of a tool Bhippi serves. Its own default
/// is 60 s, less than many of them need; the stdio bridge waits as long as this.
const TOOL_TIMEOUT_SECS: u32 = 3900;

/// `config` overrides for `thread/start` / `thread/resume`: our MCP servers as
/// streamable-HTTP entries of `mcp_servers` (the `config.toml` keys). Verified
/// live: the server starts connecting to a server given this way.
pub(crate) fn thread_config(servers: &[McpServerRef]) -> Option<Value> {
    if servers.is_empty() {
        return None;
    }
    let servers: Map<String, Value> = servers
        .iter()
        .map(|s| {
            if s.url.is_empty()
                && let Some(stdio) = &s.stdio
            {
                let env: Map<String, Value> =
                    stdio.env.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
                let entry = json!({ "command": stdio.command, "args": stdio.args, "env": env });
                return (s.name.clone(), entry);
            }
            // Bhippi's own tools may wait for a sub-chat, a long game run or
            // the user, and answer by themselves when they give up.
            let mut entry = json!({ "url": s.url, "tool_timeout_sec": TOOL_TIMEOUT_SECS });
            if !s.headers.is_empty() {
                let headers: Map<String, Value> =
                    s.headers.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
                entry["http_headers"] = Value::Object(headers);
            }
            (s.name.clone(), entry)
        })
        .collect();
    Some(json!({ "mcp_servers": servers }))
}

/// One instruction per thread, never a separate planning request.
const CODEX_PLAN: &str = "Answer simple requests directly. For multi-step work, inspect relevant context first, then publish a checklist before implementation using update_plan or, if unavailable, a standalone commentary message starting with Plan: on its own line followed by one step per line prefixed with [ ] pending, [>] active or [x] complete. Send the full list of short steps on every change. Keep one step active, update on progress, and verify results before marking done. Report blockers briefly.";

/// Params of `thread/start`, or of `thread/resume` when `resume_id` is set.
pub(crate) fn thread_params(
    cwd: &str,
    model: Option<&str>,
    mode: PermissionMode,
    servers: &[McpServerRef],
    resume_id: Option<&str>,
    instructions: Option<&str>,
) -> Value {
    let (approval, sandbox) = approval_and_sandbox(mode);
    let mut params = json!({ "cwd": cwd, "approvalPolicy": approval, "sandbox": sandbox });
    if let Some(model) = model {
        params["model"] = Value::String(model.to_owned());
    }
    if let Some(config) = thread_config(servers) {
        params["config"] = config;
    }
    // Core prepends Claude's task-tool instructions. Codex plans natively.
    let guidance = instructions.unwrap_or_default();
    if let Some(extra) = guidance.strip_prefix(bhippi_protocol::PLAN_GUIDANCE) {
        params["developerInstructions"] = json!(format!("{CODEX_PLAN}{extra}"));
    } else if !guidance.trim().is_empty() {
        params["developerInstructions"] = json!(guidance);
    }
    match resume_id {
        Some(id) => {
            params["threadId"] = Value::String(id.to_owned());
            // History is not replayed into the chat; Bhippi keeps its own.
            params["excludeTurns"] = Value::Bool(true);
        }
        None => params["serviceName"] = Value::String(CLIENT_NAME.to_owned()),
    }
    params
}

/// Params of `turn/start`. `model` and `mode` are overrides that Codex keeps
/// for later turns too (schema: "for this turn and subsequent turns").
/// `turn/steer`: more input for the running turn `turn_id` (the same input
/// items as `turn/start`; `expectedTurnId` makes a late steer fail instead
/// of landing in another turn).
pub(crate) fn steer_params(thread_id: &str, turn_id: &str, input: &UserInput) -> Value {
    let start = turn_params(thread_id, input, None, None, None);
    json!({ "threadId": thread_id, "input": start["input"], "expectedTurnId": turn_id })
}

pub(crate) fn turn_params(
    thread_id: &str,
    input: &UserInput,
    model: Option<&str>,
    mode: Option<PermissionMode>,
    effort: Option<&str>,
) -> Value {
    let (images, _) = crate::attach::split(input);
    let mut items =
        vec![json!({ "type": "text", "text": prompt_text(input), "text_elements": [] })];
    // `LocalImageUserInput` (verified schema): Codex reads the file itself,
    // so a too-big image is replaced by a smaller copy.
    items.extend(images.iter().map(|path| {
        let path = crate::attach::local_image(path);
        json!({ "type": "localImage", "path": path.to_string_lossy() })
    }));
    let mut params = json!({ "threadId": thread_id, "input": items });
    if let Some(model) = model {
        params["model"] = Value::String(model.to_owned());
    }
    // `ReasoningEffort` is a non-empty string the model advertises (verified
    // schema; 0.172.0 lists low, medium, high, xhigh, max, ultra).
    if let Some(effort) = effort.filter(|e| !e.is_empty()) {
        params["effort"] = Value::String(effort.to_owned());
    }
    if let Some(mode) = mode {
        params["approvalPolicy"] = Value::String(approval_and_sandbox(mode).0.to_owned());
        params["sandboxPolicy"] = sandbox_policy(mode);
    }
    params
}

/// The prompt text; attached files other than images (which go as
/// `localImage` items) are listed as absolute paths after it.
pub(crate) fn prompt_text(input: &UserInput) -> String {
    let (_, others) = crate::attach::split(input);
    crate::attach::text_with_files(&input.text, &others)
}

/// The questions of `item/tool/requestUserInput` (verified schema,
/// EXPERIMENTAL there): `{questions: [{id, header, question, isOther,
/// isSecret, options: [{label, description}] | null}]}`. A question with
/// no options asks for free text.
pub(crate) fn user_input_questions(params: &Value) -> Vec<Question> {
    let Some(list) = params.get("questions").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|q| {
            let text = |k: &str| q.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
            let id = text("id");
            if id.is_empty() {
                return None;
            }
            let options: Vec<QuestionOption> = q
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|o| {
                            Some(QuestionOption {
                                label: o.get("label").and_then(Value::as_str)?.to_owned(),
                                description: o
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let is_other = q.get("isOther").and_then(Value::as_bool).unwrap_or(false);
            Some(Question {
                id,
                header: text("header"),
                question: text("question"),
                allow_other: is_other || options.is_empty(),
                options,
                multi_select: false,
            })
        })
        .collect()
}

/// `ToolRequestUserInputResponse` (verified schema): question id →
/// `{answers: [..]}`. Skipped or unanswered questions are left out.
pub(crate) fn user_input_response(questions: &[Question], answers: &[QuestionAnswer]) -> Value {
    let map: Map<String, Value> = questions
        .iter()
        .zip(answers)
        .filter(|(_, a)| !a.is_empty())
        .map(|(q, a)| (q.id.clone(), json!({ "answers": a.values() })))
        .collect();
    json!({ "answers": map })
}

/// Whether `account/read` shows a usable sign-in. Verified signed-out answer
/// (empty `CODEX_HOME`): `{"account":null,"userId":null,"requiresOpenaiAuth":true}`.
/// A null account is fine when the provider needs no OpenAI auth.
pub(crate) fn account_signed_in(response: &Value) -> bool {
    let has_account = response.get("account").is_some_and(|a| !a.is_null());
    let requires = response.get("requiresOpenaiAuth").and_then(Value::as_bool).unwrap_or(true);
    has_account || !requires
}

/// Sign-in and identity from `account/read`. Schema (0.172.0,
/// `GetAccountResponse`): `account` is `null` or one of `{type:"chatgpt",
/// email, planType, workspaceName?}`, `{type:"apiKey"}`, `{type:"amazonBedrock"}`,
/// `{type:"gcp"}`.
pub(crate) fn account_status(response: &Value) -> bhippi_protocol::AccountStatusReport {
    let account = response.get("account").filter(|a| a.is_object());
    let text = |k: &str| {
        account
            .and_then(|a| a.get(k))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let identity = bhippi_protocol::AccountIdentity {
        email: text("email"),
        org_id: None,
        org_name: text("workspaceName"),
        plan: text("planType").and_then(|p| bhippi_protocol::plan_display(&p)),
    };
    bhippi_protocol::AccountStatusReport {
        logged_in: Some(account_signed_in(response)),
        identity: (identity != bhippi_protocol::AccountIdentity::default()).then_some(identity),
    }
}

/// The answer to an approval request. Verified decisions: commands take
/// `accept | acceptForSession | decline | cancel` (plus amendment objects),
/// file changes the same four strings. `humanCommand` approvals allow only a
/// one-time decision, so "always" becomes `accept` there.
pub(crate) fn approval_decision(
    decision: bhippi_protocol::ApprovalDecision,
    session_allowed: bool,
) -> &'static str {
    use bhippi_protocol::ApprovalDecision as D;
    match decision {
        D::AllowOnce => "accept",
        D::AllowAlways if session_allowed => "acceptForSession",
        D::AllowAlways => "accept",
        D::Deny => "decline",
    }
}

pub(crate) fn plan_items(plan: &Value) -> Option<Vec<PlanItem>> {
    let steps = plan.as_array()?;
    Some(
        steps
            .iter()
            .filter_map(|s| {
                let content = s.get("step").and_then(Value::as_str)?.to_owned();
                let status = match s.get("status").and_then(Value::as_str) {
                    Some("inProgress" | "in_progress") => PlanItemStatus::InProgress,
                    Some("completed") => PlanItemStatus::Completed,
                    _ => PlanItemStatus::Pending,
                };
                Some(PlanItem { content, status, active_form: None })
            })
            .collect(),
    )
}

/// `FileUpdateChange` (`{path, kind:{type:add|delete|update, move_path}, diff}`)
/// → the file events it implies. A move is the old path deleted and the new
/// one created.
pub(crate) fn file_changes(change: &Value) -> Vec<(String, FileChange)> {
    let Some(path) = change.get("path").and_then(Value::as_str) else { return Vec::new() };
    let kind = change.get("kind").unwrap_or(&Value::Null);
    match kind.get("type").and_then(Value::as_str) {
        Some("add") => vec![(path.to_owned(), FileChange::Created)],
        Some("delete") => vec![(path.to_owned(), FileChange::Deleted)],
        _ => match kind.get("move_path").and_then(Value::as_str).filter(|p| !p.is_empty()) {
            Some(to) => {
                vec![(path.to_owned(), FileChange::Deleted), (to.to_owned(), FileChange::Created)]
            }
            None => vec![(path.to_owned(), FileChange::Modified)],
        },
    }
}

/// A title for a `fileChange` item's changes.
pub(crate) fn file_change_title(changes: &[Value]) -> String {
    let paths: Vec<(&str, Option<&str>)> = changes
        .iter()
        .filter_map(|c| {
            let path = c.get("path").and_then(Value::as_str)?;
            Some((path, c.pointer("/kind/type").and_then(Value::as_str)))
        })
        .collect();
    match paths.as_slice() {
        [] => "Edit files".to_owned(),
        [(path, Some("add"))] => format!("Create {path}"),
        [(path, Some("delete"))] => format!("Delete {path}"),
        [(path, _)] => format!("Edit {path}"),
        many => format!("Edit {} files", many.len()),
    }
}

/// The diffs of a `fileChange` item, one after another.
pub(crate) fn file_change_diff(changes: &[Value]) -> Option<String> {
    let text = changes
        .iter()
        .filter_map(|c| {
            let path = c.get("path").and_then(Value::as_str)?;
            let diff = c.get("diff").and_then(Value::as_str).unwrap_or_default();
            Some(if diff.is_empty() { path.to_owned() } else { format!("{path}\n{diff}") })
        })
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}

/// First line, at most 200 characters.
pub(crate) fn one_line(text: &str) -> String {
    let trimmed = text.trim();
    let line = trimmed.lines().next().unwrap_or_default();
    let mut out: String = line.chars().take(200).collect();
    if out.len() < line.len() || trimmed.lines().nth(1).is_some() {
        out.push('…');
    }
    out
}

/// One shell word from the start of `text` (quotes removed) and what follows.
fn shell_word(text: &str) -> (String, &str) {
    let text = text.trim_start();
    let mut chars = text.char_indices();
    let Some((_, first)) = chars.next() else {
        return (String::new(), "");
    };
    let mut word = String::new();
    match first {
        '"' => {
            while let Some((i, c)) = chars.next() {
                match c {
                    '"' => return (word, &text[i + 1..]),
                    // Codex doubles backslashes and escapes quotes inside "…".
                    '\\' => match chars.clone().next() {
                        Some((_, next @ ('"' | '\\'))) => {
                            word.push(next);
                            chars.next();
                        }
                        _ => word.push('\\'),
                    },
                    _ => word.push(c),
                }
            }
            (word, "")
        }
        '\'' => match text[1..].find('\'') {
            Some(end) => (text[1..=end].to_owned(), &text[end + 2..]),
            None => (text[1..].to_owned(), ""),
        },
        _ => {
            let end = text.find(char::is_whitespace).unwrap_or(text.len());
            (text[..end].to_owned(), &text[end..])
        }
    }
}

/// What a command does, for a row label: the script without the shell that
/// runs it. Codex reports `"C:\\…\\powershell.exe" -Command "cargo test"`;
/// the label is `cargo test`. Other commands are returned on one line as is.
pub(crate) fn command_label(command: &str) -> String {
    const SHELLS: [&str; 7] = ["powershell", "pwsh", "cmd", "bash", "sh", "zsh", "fish"];
    const RUN: [&str; 6] = ["-command", "-c", "/c", "-lc", "-ic", "/d/c"];
    let (program, mut rest) = shell_word(command);
    let name = program.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    if SHELLS.contains(&name) {
        // Flags before the script (-NoProfile, -ExecutionPolicy Bypass, /d …).
        for _ in 0..8 {
            let (flag, after) = shell_word(rest);
            if flag.is_empty() {
                break;
            }
            rest = after;
            if RUN.contains(&flag.to_ascii_lowercase().as_str()) {
                let script = rest.trim();
                let (word, tail) = shell_word(script);
                // One quoted argument is the whole script; otherwise keep it raw.
                let script = if tail.trim().is_empty() { word.trim() } else { script };
                if !script.is_empty() {
                    return one_line(script);
                }
                break;
            }
        }
    }
    one_line(command)
}

/// The whole command of an approval, for its card and the user's allow rules:
/// like [`command_label`] without the shell around it, but never shortened,
/// and left as it is when anything but plain shell flags comes before the
/// script (`powershell -File x.ps1 -Command "cargo test"` runs `x.ps1`).
pub(crate) fn whole_command(command: &str) -> String {
    const SHELLS: [&str; 7] = ["powershell", "pwsh", "cmd", "bash", "sh", "zsh", "fish"];
    const RUN: [&str; 6] = ["-command", "-c", "/c", "-lc", "-ic", "/d/c"];
    const PLAIN: [&str; 7] = ["-noprofile", "-nologo", "-noninteractive", "/d", "/s", "-l", "-i"];
    let whole = command.trim().to_owned();
    let (program, mut rest) = shell_word(command);
    let name = program.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    // A shell by its name or full path, not one lying in the project.
    let known = !program.contains(['/', '\\']) || std::path::Path::new(&program).is_absolute();
    if !SHELLS.contains(&name) || !known {
        return whole;
    }
    loop {
        let (flag, after) = shell_word(rest);
        rest = after;
        let flag = flag.to_ascii_lowercase();
        if RUN.contains(&flag.as_str()) {
            let script = rest.trim();
            let (word, tail) = shell_word(script);
            let script = if tail.trim().is_empty() { word.trim() } else { script };
            return if script.is_empty() { whole } else { script.to_owned() };
        } else if flag == "-executionpolicy" {
            rest = shell_word(rest).1;
        } else if !PLAIN.contains(&flag.as_str()) {
            return whole;
        }
    }
}

/// Title of a `webSearch` item from its `query` and `action`.
pub(crate) fn web_search_title(item: &Value) -> String {
    fn text(v: Option<&Value>) -> Option<&str> {
        v.and_then(Value::as_str).filter(|s| !s.trim().is_empty())
    }
    let action = item.get("action").unwrap_or(&Value::Null);
    if action.get("type").and_then(Value::as_str) == Some("openPage")
        && let Some(url) = text(action.get("url"))
    {
        return format!("Open {url}");
    }
    match text(item.get("query")).or_else(|| text(action.get("query"))) {
        Some(query) => format!("Search the web for {}", one_line(query)),
        None => "Search the web".to_owned(),
    }
}

/// Text of an MCP tool result (`{content:[ContentBlock], structuredContent}`).
pub(crate) fn mcp_result_text(result: &Value) -> Option<String> {
    let text = result
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| match b.get("type").and_then(Value::as_str)? {
                    "text" => b.get("text").and_then(Value::as_str).map(str::to_owned),
                    "image" => Some(crate::tool_images::image_text(b)),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    if !text.is_empty() {
        return Some(text);
    }
    result.get("structuredContent").filter(|v| !v.is_null()).map(Value::to_string)
}

/// Compact JSON for tool input; `None` when absent.
pub(crate) fn compact_json(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// One window of a bucket (`RateLimitWindow`, verified: `{usedPercent:
/// int32, windowDurationMins?: int64, resetsAt?: int64}`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Window {
    /// `primary` or `secondary`.
    pub slot: &'static str,
    pub used: f64,
    pub minutes: Option<i64>,
    pub resets_at: Option<i64>,
}

/// The latest reading of one rate-limit bucket (`RateLimitSnapshot`,
/// verified: `{limitId?, limitName?, primary?, secondary?, planType?,
/// rateLimitReachedType?, credits?, ...}`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RateLimits {
    pub windows: Vec<Window>,
    pub reached: Option<String>,
    /// `planType` (`plus`, `pro`, `team`, ...).
    pub plan: Option<String>,
    /// `limitName`, for buckets other than the main `codex` one.
    pub name: Option<String>,
}

impl RateLimits {
    /// Merges a sparse `RateLimitSnapshot`: absent or null fields keep the
    /// previous value (the schema says nullable metadata "does not clear a
    /// previously observed value").
    pub(crate) fn merge(&mut self, snapshot: &Value) {
        // Each window present replaces its slot; a null one keeps the last reading.
        for slot in ["primary", "secondary"] {
            let Some(w) = snapshot.get(slot).filter(|w| w.is_object()) else { continue };
            let window = Window {
                slot,
                used: w.get("usedPercent").and_then(Value::as_f64).unwrap_or(0.0),
                minutes: w.get("windowDurationMins").and_then(Value::as_i64),
                resets_at: w.get("resetsAt").and_then(unix_seconds),
            };
            match self.windows.iter_mut().find(|old| old.slot == slot) {
                Some(old) => *old = window,
                None => self.windows.push(window),
            }
        }
        self.windows.sort_by_key(|w| w.slot != "primary");
        let text = |k: &str| snapshot.get(k).and_then(Value::as_str).map(str::to_owned);
        if let Some(reached) = text("rateLimitReachedType") {
            self.reached = Some(reached);
        }
        if let Some(plan) = text("planType") {
            self.plan = Some(plan);
        }
        if let Some(name) = text("limitName").or_else(|| text("normalModelSlug")) {
            self.name = Some(name);
        }
    }

    /// When the account can be used again: the latest reset among the full
    /// windows. `None` when no window is full (a guess would be worse).
    pub(crate) fn resets_at(&self) -> Option<i64> {
        self.windows.iter().filter(|w| w.used >= 100.0).filter_map(|w| w.resets_at).max()
    }

    /// The bucket's windows as the UI lists them, labelled by length
    /// ("5-hour limit", "Weekly limit"); a bucket other than the main one
    /// adds its name ("Weekly limit · GPT-5.5 Mini").
    pub(crate) fn limit_windows(&self, id: &str) -> Vec<LimitWindow> {
        let suffix = (id != MAIN_LIMIT).then(|| self.name.clone().unwrap_or_else(|| id.to_owned()));
        self.windows
            .iter()
            .map(|w| {
                let label = window_label_for_minutes(w.minutes);
                LimitWindow {
                    kind: format!("{id}:{}", w.slot),
                    label: match &suffix {
                        Some(name) => format!("{label} · {name}"),
                        None => label,
                    },
                    used_pct: w.used,
                    resets_at: w.resets_at,
                }
            })
            .collect()
    }

    /// The plan as shown ("Plus", "Pro Lite").
    pub(crate) fn plan_name(&self) -> Option<String> {
        self.plan.as_deref().and_then(plan_display)
    }
}

/// The main bucket's `limitId` (verified in the schema's description).
pub(crate) const MAIN_LIMIT: &str = "codex";

/// `resetsAt` as Unix seconds. The schema only says int64; the docs say Unix
/// seconds. A value that can only be milliseconds is converted (inferred).
fn unix_seconds(value: &Value) -> Option<i64> {
    let raw = value.as_i64().or_else(|| value.as_f64().map(|f| f as i64))?;
    Some(if raw > 100_000_000_000 { raw / 1000 } else { raw })
}

/// Why a failed turn means the account cannot serve this chat now, from a
/// `TurnError.codexErrorInfo` (verified enum: string variants, or objects like
/// `{"httpConnectionFailed":{"httpStatusCode":401}}`). Mapping the spend-limit
/// variants to `Quota` and the HTTP status fallbacks is inferred.
pub(crate) fn exhausted(
    info: Option<&Value>,
    limits: &RateLimits,
) -> Option<(ExhaustedReason, Option<i64>)> {
    let info = info?;
    let reason = match info.as_str() {
        Some("usageLimitExceeded") => ExhaustedReason::UsageLimit,
        Some("rateLimitExceeded") => ExhaustedReason::RateLimit,
        Some(
            "apiKeySpendLimitExceeded"
            | "projectSpendLimitExceeded"
            | "organizationSpendLimitExceeded",
        ) => ExhaustedReason::Quota,
        Some("unauthorized") => return Some((ExhaustedReason::AuthExpired, None)),
        Some(_) => return None,
        None => {
            let status = info
                .as_object()?
                .values()
                .find_map(|v| v.get("httpStatusCode").and_then(Value::as_u64))?;
            match status {
                401 | 403 => return Some((ExhaustedReason::AuthExpired, None)),
                402 => ExhaustedReason::Quota,
                429 => ExhaustedReason::RateLimit,
                _ => return None,
            }
        }
    };
    Some((reason, limits.resets_at()))
}

/// Whether a failed turn's `codexErrorInfo` says the server failed in a way
/// that may pass: an HTTP status of 500 or more (the object shape is the
/// verified one at [`exhausted`]; treating 5xx as passing is inferred).
pub(crate) fn transient(info: Option<&Value>) -> bool {
    info.and_then(Value::as_object)
        .and_then(|o| o.values().find_map(|v| v.get("httpStatusCode").and_then(Value::as_u64)))
        .is_some_and(|s| (500..600).contains(&s))
}

/// Whether an error text is about signing in (startup failures carry no
/// `codexErrorInfo`). Inferred from the verified `account/rateLimits/read`
/// refusal "codex account authentication required to read rate limits".
pub(crate) fn auth_hint(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("authentication required")
        || lower.contains("not logged in")
        || lower.contains("codex login")
        || lower.contains("unauthorized")
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::ApprovalDecision;

    use super::*;

    #[test]
    fn model_list_pages() {
        // Shaped like the 0.172.0 answer (signed out), trimmed.
        let efforts = |levels: &[&str]| -> Value {
            levels
                .iter()
                .map(|l| json!({ "reasoningEffort": l, "description": format!("{l} effort") }))
                .collect()
        };
        let page = json!({
            "data": [
                { "id": "gpt-6.2-sol", "model": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol",
                  "description": "Fast, go-to model for coding and everyday work.", "hidden": false,
                  "isDefault": true, "defaultReasoningEffort": "low",
                  "supportedReasoningEfforts": efforts(&["low", "medium", "high"]),
                  "inputModalities": ["text", "image"], "upgrade": null },
                { "id": "preset-x", "model": "gpt-x", "displayName": "", "description": "",
                  "hidden": false, "isDefault": false, "defaultReasoningEffort": "medium",
                  "supportedReasoningEfforts": [] },
                { "id": "secret", "model": "secret", "displayName": "Secret", "description": "d",
                  "hidden": true, "isDefault": false, "defaultReasoningEffort": "low",
                  "supportedReasoningEfforts": [] }
            ],
            "nextCursor": "page-2"
        });
        let (models, next) = model_page(&page);
        assert_eq!(next.as_deref(), Some("page-2"));
        assert_eq!(
            models,
            [
                ModelInfo {
                    id: "gpt-6.2-sol".into(),
                    display_name: "GPT-6.2-Sol".into(),
                    description: Some("Fast, go-to model for coding and everyday work.".into()),
                    is_default: true,
                    default_effort: Some("low".into()),
                    reasoning_efforts: vec!["low".into(), "medium".into(), "high".into()],
                },
                ModelInfo {
                    id: "gpt-x".into(),
                    display_name: "gpt-x".into(),
                    description: None,
                    is_default: false,
                    default_effort: Some("medium".into()),
                    reasoning_efforts: vec![],
                },
            ]
        );
        assert_eq!(model_page(&json!({ "data": [], "nextCursor": null })), (vec![], None));
        assert_eq!(model_page(&json!({})), (vec![], None));
    }

    #[test]
    fn modes_map_to_verified_enum_values() {
        assert_eq!(approval_and_sandbox(PermissionMode::Ask), ("untrusted", "workspace-write"));
        assert_eq!(
            approval_and_sandbox(PermissionMode::AutoEdit),
            ("on-request", "workspace-write")
        );
        assert_eq!(approval_and_sandbox(PermissionMode::Plan), ("on-request", "read-only"));
        assert_eq!(approval_and_sandbox(PermissionMode::FullAuto), ("never", "danger-full-access"));
        assert_eq!(sandbox_policy(PermissionMode::FullAuto), json!({ "type": "dangerFullAccess" }));
        assert_eq!(sandbox_policy(PermissionMode::Plan)["type"], "readOnly");
        assert_eq!(sandbox_policy(PermissionMode::Ask)["type"], "workspaceWrite");
        assert_eq!(sandbox_policy(PermissionMode::Ask)["writableRoots"], json!([]));
    }

    #[test]
    fn computer_guidance_reaches_new_and_resumed_threads() {
        let plan = bhippi_protocol::PLAN_GUIDANCE;
        let extra = "Use computer_screenshot when available.";
        let combined = format!("{plan}\n\n{extra}");
        for id in [None, Some("existing")] {
            let params = |text| thread_params(".", None, PermissionMode::Ask, &[], id, Some(text));
            assert_eq!(
                params(&combined)["developerInstructions"],
                format!("{CODEX_PLAN}\n\n{extra}")
            );
            assert_eq!(params(extra)["developerInstructions"], extra);
            assert_eq!(params(plan)["developerInstructions"], CODEX_PLAN);
            assert!(params("").get("developerInstructions").is_none());
        }
    }

    #[test]
    fn thread_and_turn_params() {
        let servers = [McpServerRef {
            name: "bhippi".into(),
            url: "http://127.0.0.1:9/mcp".into(),
            headers: vec![("Authorization".into(), "Bearer x".into())],
            stdio: None,
        }];
        let start =
            thread_params("C:\\p", Some("gpt-5"), PermissionMode::Ask, &servers, None, None);
        assert_eq!(
            start,
            json!({
                "cwd": "C:\\p", "approvalPolicy": "untrusted", "sandbox": "workspace-write",
                "model": "gpt-5", "serviceName": "bhippi",
                "config": { "mcp_servers": { "bhippi": {
                    "url": "http://127.0.0.1:9/mcp", "tool_timeout_sec": 3900,
                    "http_headers": { "Authorization": "Bearer x" }
                }}}
            })
        );
        let resume = thread_params("C:\\p", None, PermissionMode::Plan, &[], Some("t-1"), None);
        assert_eq!(
            resume,
            json!({
                "cwd": "C:\\p", "approvalPolicy": "on-request", "sandbox": "read-only",
                "threadId": "t-1", "excludeTurns": true
            })
        );

        let turn = turn_params("t-1", &UserInput::text("hi"), None, None, None);
        assert_eq!(
            turn,
            json!({ "threadId": "t-1", "input": [{ "type": "text", "text": "hi", "text_elements": [] }] })
        );
        let turn = turn_params(
            "t-1",
            &UserInput::text("hi"),
            Some("o3"),
            Some(PermissionMode::FullAuto),
            Some("xhigh"),
        );
        assert_eq!(turn["effort"], "xhigh");
        assert_eq!(turn["model"], "o3");
        assert_eq!(turn["approvalPolicy"], "never");
        assert_eq!(turn["sandboxPolicy"], json!({ "type": "dangerFullAccess" }));

        let text = prompt_text(&UserInput {
            text: "look".into(),
            files: vec!["C:\\x\\a.rs".into()],
            ..Default::default()
        });
        assert!(
            text.starts_with("look\n\nAttached files:\n- ") && text.ends_with("a.rs"),
            "{text}"
        );

        let input = UserInput {
            text: "see".into(),
            files: vec!["C:\\x\\a.rs".into(), "C:\\x\\missing.png".into()],
            ..Default::default()
        };
        let turn = turn_params("th", &input, None, None, None);
        let items = turn["input"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(!items[0]["text"].as_str().unwrap().contains("missing.png"));
        assert_eq!(items[1], json!({ "type": "localImage", "path": "C:\\x\\missing.png" }));
    }

    #[test]
    fn user_input_requests_are_read_and_answered() {
        let params = json!({ "threadId": "t", "turnId": "u", "itemId": "i", "isBlocking": true, "questions": [
            { "id": "q1", "header": "Pick", "question": "Which?", "isOther": true, "isSecret": false,
              "options": [{ "label": "A", "description": "first" }] },
            { "id": "q2", "header": "Name", "question": "What name?", "options": null },
            { "header": "no id", "question": "?" }
        ]});
        let qs = user_input_questions(&params);
        assert_eq!(qs.len(), 2);
        assert!(qs[0].allow_other && !qs[0].multi_select);
        assert_eq!(qs[0].options[0].description, "first");
        assert!(qs[1].allow_other && qs[1].options.is_empty());
        let answers = [
            QuestionAnswer { selected: vec!["A".into()], other: None },
            QuestionAnswer { selected: vec![], other: Some("Bhippi".into()) },
        ];
        assert_eq!(
            user_input_response(&qs, &answers),
            json!({ "answers": { "q1": { "answers": ["A"] }, "q2": { "answers": ["Bhippi"] } } })
        );
        assert_eq!(user_input_response(&qs, &[]), json!({ "answers": {} }));
    }

    #[test]
    fn account_states() {
        // Captured from codex-cli 0.172.0 with an empty CODEX_HOME.
        let signed_out =
            json!({"account":null,"userId":null,"requiresOpenaiAuth":true,"workspaceRouting":null});
        assert!(!account_signed_in(&signed_out));
        assert!(account_signed_in(&json!({
            "account": { "type": "chatgpt", "email": "a@b.c", "planType": "plus", "workspaceName": null },
            "userId": "u", "requiresOpenaiAuth": true
        })));
        assert!(account_signed_in(
            &json!({ "account": { "type": "apiKey" }, "requiresOpenaiAuth": true })
        ));
        // A provider that needs no OpenAI sign-in.
        assert!(account_signed_in(&json!({ "account": null, "requiresOpenaiAuth": false })));

        let report = account_status(&signed_out);
        assert_eq!((report.logged_in, report.identity), (Some(false), None));
        let report = account_status(&json!({
            "account": { "type": "chatgpt", "email": "a@b.c", "planType": "plus", "workspaceName": "Acme" },
            "userId": "u", "requiresOpenaiAuth": true
        }));
        assert_eq!(report.logged_in, Some(true));
        let identity = report.identity.unwrap();
        assert_eq!(identity.email.as_deref(), Some("a@b.c"));
        assert_eq!(identity.plan.as_deref(), Some("Plus"));
        assert_eq!(identity.org_name.as_deref(), Some("Acme"));
    }

    #[test]
    fn approval_decisions() {
        assert_eq!(approval_decision(ApprovalDecision::AllowOnce, true), "accept");
        assert_eq!(approval_decision(ApprovalDecision::AllowAlways, true), "acceptForSession");
        assert_eq!(approval_decision(ApprovalDecision::AllowAlways, false), "accept");
        assert_eq!(approval_decision(ApprovalDecision::Deny, true), "decline");
    }

    #[test]
    fn an_approvals_command_is_whole() {
        let ps =
            |script: &str| format!(r#""C:\\W\\powershell.exe" -NoProfile -Command "{script}""#);
        assert_eq!(whole_command(&ps("cargo test")), "cargo test");
        assert_eq!(whole_command("bash -lc 'cargo test\nrm -rf src'"), "cargo test\nrm -rf src");
        let long = format!("cargo test {} ; del src", "x".repeat(300));
        assert_eq!(whole_command(&ps(&long)), long);
        for kept in [
            "powershell -File evil.ps1 -Command \"cargo test\"",
            r#"tools\bash.exe -c "cargo test""#,
            "cargo test",
            "bash",
        ] {
            assert_eq!(whole_command(kept), kept);
        }
    }

    #[test]
    fn plans_and_file_changes() {
        let items = plan_items(&json!([
            { "step": "a", "status": "completed" },
            { "step": "b", "status": "inProgress" },
            { "step": "c", "status": "pending" },
            { "status": "pending" }
        ]))
        .unwrap_or_default();
        assert_eq!(
            items.iter().map(|i| (i.content.as_str(), i.status)).collect::<Vec<_>>(),
            [
                ("a", PlanItemStatus::Completed),
                ("b", PlanItemStatus::InProgress),
                ("c", PlanItemStatus::Pending)
            ]
        );

        let add = json!({ "path": "C:\\p\\new.txt", "kind": { "type": "add" }, "diff": "+hi" });
        let update = json!({ "path": "a.rs", "kind": { "type": "update", "move_path": null }, "diff": "@@" });
        let moved = json!({ "path": "a.rs", "kind": { "type": "update", "move_path": "b.rs" }, "diff": "" });
        let delete = json!({ "path": "old.rs", "kind": { "type": "delete" }, "diff": "" });
        assert_eq!(file_changes(&add), [("C:\\p\\new.txt".to_owned(), FileChange::Created)]);
        assert_eq!(file_changes(&update), [("a.rs".to_owned(), FileChange::Modified)]);
        assert_eq!(
            file_changes(&moved),
            [("a.rs".to_owned(), FileChange::Deleted), ("b.rs".to_owned(), FileChange::Created)]
        );
        assert_eq!(file_changes(&delete), [("old.rs".to_owned(), FileChange::Deleted)]);
        assert_eq!(file_change_title(std::slice::from_ref(&add)), "Create C:\\p\\new.txt");
        assert_eq!(file_change_title(std::slice::from_ref(&update)), "Edit a.rs");
        assert_eq!(file_change_title(&[add.clone(), update.clone()]), "Edit 2 files");
        assert_eq!(file_change_title(&[]), "Edit files");
        assert_eq!(
            file_change_diff(&[add, delete]).as_deref(),
            Some("C:\\p\\new.txt\n+hi\nold.rs")
        );
    }

    #[test]
    fn titles_and_results() {
        assert_eq!(one_line("cargo test\n--all"), "cargo test…");
        // The shell that runs a command is not what the command does.
        for (command, label) in [
            (
                r#""C:\\WINDOWS\\System32\\WindowsPowerShell\\v1.0\\powershell.exe" -Command "cargo test -p bhippi-ui""#,
                "cargo test -p bhippi-ui",
            ),
            (
                r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -NoProfile -Command "Get-Content \"a b.txt\"""#,
                r#"Get-Content "a b.txt""#,
            ),
            (r"powershell.exe -NoLogo -Command git status --short", "git status --short"),
            ("/bin/bash -lc 'rg -n \"fn main\" src'", "rg -n \"fn main\" src"),
            (r"C:\WINDOWS\system32\cmd.exe /c dir", "dir"),
            ("cargo build -p bhippi", "cargo build -p bhippi"),
            ("bash script.sh", "bash script.sh"),
            (r#""C:\\x\\powershell.exe" -Command """#, r#""C:\\x\\powershell.exe" -Command """#),
        ] {
            assert_eq!(command_label(command), label, "{command}");
        }
        assert_eq!(
            web_search_title(
                &json!({ "query": "rust async", "action": { "type": "search", "query": "rust async", "queries": null } })
            ),
            "Search the web for rust async"
        );
        assert_eq!(
            web_search_title(
                &json!({ "query": "", "action": { "type": "openPage", "url": "https://x.y" } })
            ),
            "Open https://x.y"
        );
        assert_eq!(web_search_title(&json!({ "query": "", "action": null })), "Search the web");
        assert_eq!(
            mcp_result_text(
                &json!({ "content": [{ "type": "text", "text": "ok" }], "structuredContent": null })
            )
            .as_deref(),
            Some("ok")
        );
        assert_eq!(
            mcp_result_text(&json!({ "content": [], "structuredContent": { "a": 1 } })).as_deref(),
            Some(r#"{"a":1}"#)
        );
        assert_eq!(mcp_result_text(&json!({ "content": [] })), None);
    }

    #[test]
    fn classifies_account_failures() {
        let mut limits = RateLimits::default();
        limits.merge(&json!({
            "limitId": "codex", "limitName": null,
            "primary": { "usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1_767_225_600 },
            "secondary": { "usedPercent": 40, "windowDurationMins": 10080, "resetsAt": 1_767_800_000 },
            "credits": null, "planType": "plus", "rateLimitReachedType": "rate_limit_reached"
        }));
        assert_eq!(limits.resets_at(), Some(1_767_225_600));
        // A sparse update without windows keeps the last reading.
        limits.merge(&json!({ "limitId": "codex", "primary": null, "secondary": null }));
        assert_eq!(limits.resets_at(), Some(1_767_225_600));
        assert_eq!(limits.reached.as_deref(), Some("rate_limit_reached"));

        assert_eq!(
            exhausted(Some(&json!("usageLimitExceeded")), &limits),
            Some((ExhaustedReason::UsageLimit, Some(1_767_225_600)))
        );
        assert_eq!(
            exhausted(Some(&json!("rateLimitExceeded")), &RateLimits::default()),
            Some((ExhaustedReason::RateLimit, None))
        );
        assert_eq!(
            exhausted(Some(&json!("organizationSpendLimitExceeded")), &RateLimits::default()),
            Some((ExhaustedReason::Quota, None))
        );
        assert_eq!(
            exhausted(Some(&json!("unauthorized")), &limits),
            Some((ExhaustedReason::AuthExpired, None))
        );
        assert_eq!(
            exhausted(
                Some(&json!({ "responseStreamConnectionFailed": { "httpStatusCode": 401 } })),
                &limits
            ),
            Some((ExhaustedReason::AuthExpired, None))
        );
        assert_eq!(
            exhausted(Some(&json!({ "httpConnectionFailed": { "httpStatusCode": 503 } })), &limits),
            None
        );
        assert_eq!(exhausted(Some(&json!("contextWindowExceeded")), &limits), None);
        assert!(transient(Some(&json!({ "httpConnectionFailed": { "httpStatusCode": 503 } }))));
        assert!(!transient(Some(&json!({ "httpConnectionFailed": { "httpStatusCode": 401 } }))));
        assert!(!transient(Some(&json!("usageLimitExceeded"))));
        assert_eq!(exhausted(None, &limits), None);

        // Milliseconds are taken as such (inferred safety net).
        let mut ms = RateLimits::default();
        ms.merge(&json!({ "primary": { "usedPercent": 100, "resetsAt": 1_767_225_600_000_i64 } }));
        assert_eq!(ms.resets_at(), Some(1_767_225_600));
    }

    #[test]
    fn auth_hints() {
        assert!(auth_hint("codex account authentication required to read rate limits"));
        assert!(auth_hint("401 Unauthorized"));
        assert!(!auth_hint("thread not found"));
    }

    #[test]
    fn command_only_mcp_servers_become_command_entries() {
        let config = thread_config(&[McpServerRef {
            name: "files".into(),
            url: String::new(),
            headers: Vec::new(),
            stdio: Some(bhippi_protocol::StdioServer {
                command: "npx".into(),
                args: vec!["server-files".into()],
                env: vec![("ROOT".into(), "D:/x".into())],
            }),
        }]);
        assert_eq!(
            config,
            Some(json!({ "mcp_servers": { "files": {
                "command": "npx", "args": ["server-files"], "env": { "ROOT": "D:/x" }
            }}}))
        );
    }
}
