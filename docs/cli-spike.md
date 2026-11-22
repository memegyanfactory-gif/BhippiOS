# CLI adapter spike: facts per CLI (researched 2026-11-22)

Method: every claim below was read from an official docs site or official GitHub repo on 2026-11-22. Pages were read through a fetch tool that summarizes pages with a small model, so exact field names should be re-checked against generated schemas / `--help` before coding (the Codex `generate-ts` and `generate-json-schema` commands are the right check for Codex). Anything I could not confirm from a primary source is marked **UNVERIFIED**. Nothing was installed or run.

Big surprises since mid-2025 (all verified below):
- **Gemini CLI is being retired for consumers.** Free, Google AI Pro/Ultra access moved to **Antigravity CLI (`agy`)** on 2026-06-18. Gemini CLI survives for paid API keys / Enterprise only.
- **Kimi CLI (Python) is archived**; replaced by **Kimi Code CLI** (still binary `kimi`, Node-based native binary, new config dir `~/.kimi-code`).
- **OpenCode now has a V2** (new HTTP server API, breaking vs V1). Repo home is now `github.com/anomalyco/opencode`.
- **xAI has an official CLI: "Grok Build", binary `grok`** (beta).
- **Antigravity FAQ says wrapping `agy` inside third-party apps is not supported under consumer plans.** Policy risk for Bhippi OS.

---

## 0. Agent Client Protocol (ACP)

- Spec site: https://agentclientprotocol.com/protocol/overview . JSON-RPC 2.0. Wire `protocolVersion` is **1** (`initialize` response shows `protocolVersion: 1`, per https://agentclientprotocol.com/protocol/session-setup).
- Latest schema release: **v1.34.1** (page says "21 Nov", year not shown, tagged Latest); **v2.0.0-beta.3** is a pre-release (https://github.com/agentclientprotocol/agent-client-protocol/releases). Claude adapter says it can negotiate "ACP v2 (Preview)" and `CLAUDE_AGENT_ACP_PROTOCOL` can pin `v1`/`v2`/`auto` (https://github.com/zed-industries/claude-agent-acp). Pin v1 in our client.
- TypeScript SDK: **`@agentclientprotocol/sdk`**; new fluent API is `agent()` / `client()`; the older `AgentSideConnection` / `ClientSideConnection` are deprecated but work (https://agentclientprotocol.com/libraries/typescript).
- Methods (https://agentclientprotocol.com/protocol/overview): agent side `initialize`, `authenticate`, `session/new`, `session/prompt`; optional `session/load` (needs `loadSession` capability), `session/set_mode`, `logout`; notification `session/cancel`. Client side `session/request_permission` (baseline), optional `fs/read_text_file`, `fs/write_text_file`, `terminal/*`, `elicitation/create`; notification `session/update`.
- `session/new` params: `cwd` (absolute, required), `mcpServers`, optional `additionalDirectories`, `systemPrompt`; returns `sessionId`. `mcpServers` entries: stdio `{name, command (absolute), args[], env:[{name,value}]}` (all agents must support); http `{type:"http", name, url, headers:[{name,value}]}` only if `mcpCapabilities.http`; sse (deprecated) only if `mcpCapabilities.sse`. `session/load` (replays history as `session/update`) and `session/resume` (no replay, needs `sessionCapabilities.resume`) both take `sessionId, cwd, mcpServers`. (https://agentclientprotocol.com/protocol/session-setup)
- Exact shape of the `session/request_permission` response (outcome / optionId) and the `session/update` union beyond `agent_message_chunk`: **UNVERIFIED** here; take from the SDK types.
- Agents listed in the ACP registry include Claude Agent, Codex CLI, OpenCode, OpenCode V2, Kimi CLI, Kimi Code, Gemini CLI, Google Antigravity, Grok Build (https://zed.dev/acp, https://agentclientprotocol.com/get-started/agents).

| CLI | ACP entry point | Source |
|---|---|---|
| Claude Code | not native; adapter `@agentclientprotocol/claude-agent-acp` (wraps Claude Agent SDK; Windows x64/arm64 standalone exe bundles `claude`; `CLAUDE_CODE_EXECUTABLE` to use own CLI) | https://github.com/zed-industries/claude-agent-acp |
| Codex | not native; adapter `npx -y @agentclientprotocol/codex-acp` (`CODEX_PATH` to pick binary; Windows not mentioned) | https://github.com/agentclientprotocol/codex-acp |
| OpenCode | `opencode acp` | https://opencode.ai/docs/acp/ |
| Gemini CLI | `gemini --acp` (CLI reference still lists `--experimental-acp`; check `gemini --help`) | https://geminicli.com/docs/cli/acp-mode/ , https://raw.githubusercontent.com/google-gemini/gemini-cli/main/docs/cli/cli-reference.md |
| Antigravity | `agy acp` | https://antigravity.google/docs/cli/acp |
| Grok Build | `grok agent stdio` | https://docs.x.ai/build/cli/headless-scripting |
| Kimi Code | `kimi acp` | https://moonshotai.github.io/kimi-code/en/reference/kimi-acp |

---

## 1. Claude Code (Anthropic) + Claude Agent SDK (TypeScript)

**a. Install / Windows.** Native Windows supported (no WSL needed). PowerShell: `irm https://claude.ai/install.ps1 | iex`; CMD: `curl -fsSL https://claude.ai/install.cmd -o install.cmd && install.cmd && del install.cmd`; WinGet: `winget install Anthropic.ClaudeCode`; npm: `npm install -g @anthropic-ai/claude-code@latest` (Node 22+, installs the same native binary). Binary `claude` (`claude.exe`, `%USERPROFILE%\.local\bin`). Git for Windows is optional (Bash tool); without it PowerShell tool is used. Sandboxing not supported on native Windows. https://code.claude.com/docs/en/setup

**b. Transport.** Best: **Claude Agent SDK**, npm `@anthropic-ai/claude-agent-sdk`. `query({prompt: string | AsyncIterable<SDKUserMessage>, options}): Query` where `Query` is an `AsyncGenerator<SDKMessage>` plus control methods; multi-turn = pass an async iterable (streaming input mode) or `streamInput()`. https://code.claude.com/docs/en/agent-sdk/typescript . The SDK spawns the `claude` binary and talks stream-JSON; `options.env` replaces the child env (spread `process.env`).
Raw CLI equivalent: `claude -p --input-format stream-json --output-format stream-json --verbose [--include-partial-messages] [--replay-user-messages]` (https://code.claude.com/docs/en/cli-reference). Raw stdin message schema and the raw control-protocol for permissions are not documented on the pages read: **UNVERIFIED**; use the SDK.
Message shapes (SDK doc):
- Init: `{type:"system", subtype:"init", session_id, model, permissionMode, tools, mcp_servers:[{name,status}], apiKeySource, claude_code_version, cwd, ...}`.
- Streamed text: with `includePartialMessages`, `{type:"stream_event", event: BetaRawMessageStreamEvent, ...}` (main session only); full turns arrive as `SDKAssistantMessage` / `SDKUserMessage` (tool_use / tool_result blocks inside).
- Tool progress: `{type:"tool_progress", tool_use_id, tool_name, elapsed_time_seconds, heartbeat?}` (heartbeat every 30 s). Task/subagent: `system` subtypes `task_started`, `task_progress`, `task_updated`, `task_notification`, `background_tasks_changed`.
- Session state: set `CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS=1` to get `{type:"system", subtype:"session_state_changed", state:"idle"|"running"|"requires_action"}` (https://code.claude.com/docs/en/env-vars).
- Permission: SDK `options.canUseTool(toolName, input, {signal, suggestions, toolUseID, requestId, decisionReason, ...}) => Promise<{behavior:"allow", updatedInput?, updatedPermissions?} | {behavior:"deny", message, interrupt?}>`; called only when the flow falls through to a prompt. Raw CLI alternative: `--permission-prompt-tool mcp__<server>__<tool>` (an MCP tool you host answers prompts in `-p` mode).
- Interrupt: `query.interrupt()` (streaming-input mode only), resolves with `SDKControlInterruptResponse` (`still_queued` uuids) when CLI advertises `interrupt_receipt_v1`. Also AbortController.
- End of turn: `{type:"result", subtype:"success"|"error_max_turns"|"error_during_execution"|"error_max_budget_usd"|"error_max_structured_output_retries", ...}`.

**c. Resume.** CLI: `claude -r <id|name>`, `--session-id <uuid>` (choose id yourself), `--fork-session`, `-c` (https://code.claude.com/docs/en/cli-reference). SDK: `options.resume = sessionId`. `--no-session-persistence` disables saving. Transcripts keyed by cwd, so resume from same cwd.

**d. Usage.** Yes. `result` message has `total_cost_usd` (estimate), `usage` (main loop only), `modelUsage` (per model, includes subagents; "prefer for accounting"), `num_turns`, `duration_ms`, `terminal_reason`, `permission_denials`. `thinking_tokens` message gives running thinking-token estimate. Context-window size field inside `modelUsage`: **UNVERIFIED**. Sending `/context` or `/usage` as a prompt returns text as an assistant message. (SDK doc above)

**e. Limit / auth signals.**
- `{type:"rate_limit_event", rate_limit_info:{status:"allowed"|"allowed_warning"|"rejected", resetsAt?: number, utilization?, errorCode?:"credits_required", canUserPurchaseCredits?, hasChargeableSavedPaymentMethod?, overageEnabled?}}`. `resetsAt` is a reset time (unit presumably epoch; **UNVERIFIED** whether s or ms). `credits_required` needs v2.1.181+.
- `SDKAssistantMessage.error?`: `authentication_failed | oauth_org_not_allowed | account_on_hold | billing_error | rate_limit | overloaded | invalid_request | model_not_found | server_error | max_output_tokens | cloud_credential_error | unknown` (429 quota = `rate_limit`; 529 = `overloaded` on `api_retry` events).
- `tool_progress.subagent_retry.error_category` uses the same tokens. `auth_status` message `{isAuthenticating, output, error?}` during auth flows.

**f. Storage / profiles.** `~/.claude` = `%USERPROFILE%\.claude`; **`CLAUDE_CONFIG_DIR`** relocates it, and `.claude.json` (otherwise `~/.claude.json`) moves with it. Holds `.credentials.json`, `projects/<project>/<session>.jsonl` transcripts, settings, history (https://code.claude.com/docs/en/claude-directory). Whether Windows also uses Credential Manager: **UNVERIFIED**. API key: `ANTHROPIC_API_KEY` (always used in `-p` when present, overrides subscription; https://code.claude.com/docs/en/env-vars). `CLAUDE_CODE_OAUTH_TOKEN` for headless subscription auth: **UNVERIFIED** (page truncated).

**g. MCP.** CLI `--mcp-config <json file or string...>` (space-separated), `--strict-mcp-config` to ignore other sources; in `-p` it waits for servers up to `MCP_TIMEOUT` (30 s) (cli-reference). SDK `options.mcpServers: Record<string, {type?:"stdio",command,args,env} | {type:"sse",...} | {type:"http", url, headers?} | sdk-instance>`. Localhost HTTP: `{ours:{type:"http",url:"http://127.0.0.1:PORT/mcp"}}`. Also in-process SDK servers.

**h. Model / permission mode.** Start: `--model <alias|full>` (aliases `sonnet|opus|haiku|fable`), `--permission-mode default|acceptEdits|plan|auto|dontAsk|bypassPermissions|manual` (cli-reference). SDK `options.model`, `options.permissionMode`. Mid-session (streaming input only): `query.setPermissionMode(mode)`, `query.setModel(model?)`.

---

## 2. OpenAI Codex CLI

**a. Install / Windows.** `npm install -g @openai/codex`; Homebrew `brew install --cask codex`; PowerShell `powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex"` (https://github.com/openai/codex). Binary `codex`. **Native Windows supported** (PowerShell + Windows sandbox, no WSL needed; WSL optional). Sandbox impls `mxc` (recommended, recent Win 11), `elevated`, `unelevated`; Win 11 recommended, Win 10 1809+ best effort (https://learn.chatgpt.com/docs/windows/windows-sandbox). Docs have moved from developers.openai.com to learn.chatgpt.com.

**b. Transport.** Best: **`codex app-server`** (marked Experimental; may change). Default stdio JSONL: `codex app-server` (= `--listen stdio://`); also `--listen ws://127.0.0.1:4500` (experimental/unsupported), `unix://`, `off` (https://learn.chatgpt.com/docs/developer-commands?surface=cli , https://learn.chatgpt.com/docs/app-server). Framing: JSON-RPC 2.0 with the `"jsonrpc":"2.0"` field **omitted**, one JSON per line. Types can be generated: `codex app-server generate-ts` / `generate-json-schema`.
Flow:
1. `initialize` `{clientInfo:{name,title,version}}` then `initialized` notification (else "Not initialized" error). Optional capability flags e.g. `experimentalApi`, `requiredHumanApproval`.
2. `thread/start` `{model, cwd, approvalPolicy, sandbox, serviceName}` -> thread id; notification `thread/started`.
3. `turn/start` `{threadId, input, [model, effort, cwd, sandboxPolicy, approvalPolicy, summary, outputSchema]}`.
4. Stream notifications: `item/started`, `item/agentMessage/delta`, `item/completed`, `turn/completed` (status `completed|interrupted|failed`). Item types: `userMessage, agentMessage, plan, reasoning, commandExecution, fileChange, mcpToolCall, dynamicToolCall, collabToolCall, webSearch, imageView, contextCompaction, ...`; items carry `startedAtMs/completedAtMs`.
5. Approvals are server->client requests: `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`; answer with decision `accept | acceptForSession | decline | cancel` (command also `{acceptWithExecpolicyAmendment:{execpolicy_amendment:[...]}}`). Also `item/permissions/requestApproval` and `mcpServer/elicitation/request` (response shapes **UNVERIFIED**).
6. Interrupt: `turn/interrupt` -> turn ends `status:"interrupted"`. `turn/steer` exists (mentioned only in passing; params **UNVERIFIED**).
Simpler non-interactive alternative: `codex exec --json` (JSONL events; one-shot, no approval round trip) (developer-commands page). `codex mcp-server` exists in old versions: not documented on the page read, **UNVERIFIED**.

**c. Resume.** App-server: `thread/resume {threadId, [excludeTurns]}` (uses thread's saved provider; cannot switch provider). CLI: `codex resume <id>` / `codex exec resume [SESSION_ID] [--last] [--all]`.

**d. Usage.** Notification `thread/tokenUsage/updated` (payload fields **UNVERIFIED**; context-window fields unknown). Plan limits: `account/rateLimits/read` -> `{rateLimits, rateLimitsByLimitId}`, each bucket `{limitId, limitName, primary, secondary: {usedPercent, windowDurationMins, resetsAt (unix seconds)}, rateLimitReachedType}`; pushed via `account/rateLimits/updated`. Cost in USD: not reported (**UNVERIFIED**).

**e. Limit / auth signals.** `error` notification `{error:{message, additionalDetails?, codexErrorInfo}, willRetry}`; `codexErrorInfo` values include `usageLimitExceeded`, `unauthorized`, `contextWindowExceeded`, `badRequest`, `sandboxError`, or objects like `{httpConnectionFailed:{httpStatusCode:503}}`. If `willRetry` true the turn stays active; fatal ends with turn `status:"failed"`. Reset time: via `account/rateLimits/*` `resetsAt`, not inside the error (inferred; **UNVERIFIED** that the error text includes it). JSON-RPC errors: `-32600/-32602/-32603`, `-32001` overloaded.

**f. Storage / profiles.** `CODEX_HOME` (default `~/.codex`): `config.toml`, `auth.json` (only if file-based credential store), `history.jsonl`, logs (https://learn.chatgpt.com/docs/config-file/config-advanced). Credential store `cli_auth_credentials_store = file|keyring|auto|ephemeral`; default keyring on `auto` means for isolated profiles set `file` so creds live under `CODEX_HOME` (https://learn.chatgpt.com/docs/auth). Sessions directory path: **UNVERIFIED** (not stated). API key: `printenv OPENAI_API_KEY | codex login --with-api-key` per auth docs; `CODEX_API_KEY` (takes precedence) is documented only on the ACP adapter page.

**g. MCP.** `config.toml`: `[mcp_servers.<name>]` stdio `command/args/env/env_vars/cwd`; streamable HTTP `url`, `bearer_token_env_var`, `http_headers`, `env_http_headers`; options `startup_timeout_sec`, `tool_timeout_sec`, `enabled_tools`, `default_tools_approval_mode` (`auto|prompt|writes|approve`). CLI: `codex mcp add <name> --url <url>` or `-- <command>` (https://learn.chatgpt.com/docs/extend/mcp?surface=cli). Per-run: `-c mcp_servers.ours.url="http://127.0.0.1:PORT/mcp"` (`-c key=value` TOML overrides are documented for the CLI; **UNVERIFIED** that `codex app-server` accepts `-c` or that `thread/start` takes a `config` object). Safe route: write a per-profile `config.toml` under that profile's `CODEX_HOME`. ACP adapter reads `CODEX_CONFIG` JSON.

**h. Model / approval.** CLI `-m/--model`, `-a/--ask-for-approval on-request|never` (list may be incomplete), `-s/--sandbox read-only|workspace-write|danger-full-access`. App-server: `thread/start` params; `turn/start` overrides become defaults for later turns on that thread (no restart needed).

---

## 3. OpenCode

Home: `github.com/anomalyco/opencode` (page shows this; ACP registry still links `sst/opencode`). OpenCode **V2** is current; V1/V2 share the `opencode` command and are not meant to be installed side by side (https://opencode.ai/docs/migrate-v1/). V2 release status (stable vs beta): **UNVERIFIED**.

**a. Install / Windows.** README lists curl `curl -fsSL https://opencode.ai/v2/install | bash`, npm `npm i -g @opencode/cli@latest`, brew `anomalyco/tap/opencode-v2` (https://github.com/sst/opencode , https://opencode.ai/docs/). **No Windows CLI install command is documented**; docs mention standalone CLI zips (x64, arm64, x64 baseline) and a beta desktop app `opencode-desktop-win-x64.exe`. WSL recommendation: **UNVERIFIED** (not found). Binary `opencode`.

**b. Transport.** Two options.
1. **ACP: `opencode acp`** (ACP v1 over stdio; `opencode auth login` first). Supports session new/load/resume/fork/list/close/delete, config options for model / effort / agent mode, slash commands, permission prompts, stdio+HTTP MCP, usage / compaction / retry updates (usage and compaction specs are "drafts or previews"). Limits: `cwd` must be absolute and the same on load/resume/fork; one prompt at a time per session; no SSE MCP; MCP HTTP OAuth not used (https://opencode.ai/docs/acp/).
2. **HTTP server (V2 API).** Spec at `/docs/openapi.json` (OpenAPI 3.1). `POST /api/session` (create), `POST /api/session/{id}/prompt`, `POST /api/session/{id}/interrupt`, `GET /api/event` (volatile SSE, filter `types`), `GET /api/experimental/session/{id}/log?after=&follow=true` (durable log), `GET /api/session/{id}/permission`, `POST /api/session/{id}/permission/{requestID}/reply`, `POST /api/session/{id}/fork`, `GET /api/session/{id}/message`. Events seen: `permission.asked`, `permission.replied`, `session.retry.scheduled`, `mcp.status.changed`. Server start flags for V2 (`opencode serve --port/--hostname`): **UNVERIFIED for V2**; the V1 CLI page documents `--port`, `--hostname`, `--cors`, and `OPENCODE_SERVER_PASSWORD` (basic auth, user `opencode`) (https://opencode.ai/v1/docs/cli/), and V2 says `OPENCODE_PASSWORD` (preferred) / `OPENCODE_SERVER_PASSWORD` still work, username fixed `opencode`. Official client package: `@opencode/client` (migrate page). Request/response body schemas: **UNVERIFIED** (read the OpenAPI).
Recommendation: ACP (stable contract, same code path as other CLIs); HTTP as fallback for features ACP lacks.
`opencode run "<prompt>" --format json` is one-shot raw events (V1 CLI doc).

**c. Resume.** CLI `opencode run -s <id>` / `-c` (+ `--fork`), `--attach <url>`. ACP `session/load|resume`. HTTP: reuse session id.

**d. Usage.** ACP usage updates (draft). HTTP token/cost fields on messages: **UNVERIFIED**.

**e. Limit / auth signals.** `session.retry.scheduled` event (HTTP) and "retry updates" (ACP). Error codes / reset time for rate limit and expired auth: **UNVERIFIED**.

**f. Storage / profiles.** Config: `~/.config/opencode/opencode.json(c)` global, project `opencode.json(c)` or `.opencode/`, system `%ProgramData%\opencode` on Windows (https://opencode.ai/docs/config/). Env: `OPENCODE_CONFIG` (file), `OPENCODE_CONFIG_DIR`, `OPENCODE_CONFIG_CONTENT` (inline JSON), `OPENCODE_PERMISSION` (V1 CLI doc, https://opencode.ai/v1/docs/cli/). `OPENCODE_DB` relocates the DB; `opencode debug paths` prints `db, home, data, config, cache, state` (https://opencode.ai/docs/cli/). Where auth credentials live and a single env var to relocate all data (XDG vars?): **UNVERIFIED**. API keys are per-provider (`opencode auth login`, or `{env:VAR}` in config).

**g. MCP.** V2 config `mcp.servers.<name>`: local `{type:"local", command:[...], environment, cwd}`; remote `{type:"remote", url, headers, oauth:false}` (https://opencode.ai/docs/mcp-servers/). Runtime: V2 HTTP `PUT /api/experimental/mcp/{server}` adds and connects. ACP: `session/new.mcpServers` (stdio/http). Inject via `OPENCODE_CONFIG_CONTENT` is also possible (documented on V1 CLI page).

**h. Model / permission.** Config `model: "provider/model"`; CLI `-m provider/model`, `--agent`. Permissions config is an ordered `permissions` array `{action, resource, effect: allow|deny|ask}` (V2 config page). ACP: config options for model/effort/agent mode; mid-session via ACP `session/set_config_option` or `set_mode` (exact ids **UNVERIFIED**).

---

## 4. Google Gemini CLI

Status (important): the repo says "Free individual access and Google AI Pro / Ultra (Google One) moved to Antigravity CLI on June 18, 2026" and "Not optimized for Gemini 4+" (https://raw.githubusercontent.com/google-gemini/gemini-cli/main/README.md). Gemini CLI remains usable with paid Gemini / Enterprise Agent Platform API keys and Code Assist Standard/Enterprise (https://developers.googleblog.com/en/an-important-update-transitioning-gemini-cli-to-antigravity-cli/). Treat as legacy; build adapter second-priority.

**a. Install / Windows.** `npm install -g @google/gemini-cli`, `npx @google/gemini-cli`, `brew install gemini-cli`. Binary `gemini`. Windows support: README install options are labeled macOS/Linux only and don't mention Windows; **UNVERIFIED** (npm package is cross-platform in practice but not confirmed in the docs read).

**b. Transport.** Best: **`gemini --acp`** (JSON-RPC 2.0 stdio; add `--debug`). Methods: `initialize, authenticate, newSession, loadSession, prompt, cancel, setSessionMode (approval level), unstable_setSessionModel`; fs ops proxied through client (https://geminicli.com/docs/cli/acp-mode/). Fallback headless: `gemini -p "<prompt>" --output-format stream-json` (JSONL one-shot; events `init`(session id, model), `message`, `tool_use`, `tool_result`, `error`, `result`(aggregated stats incl per-model token usage); field names **UNVERIFIED**) (https://raw.githubusercontent.com/google-gemini/gemini-cli/main/docs/cli/headless.md). Headless has no approval round trip or multi-turn stdin session (**UNVERIFIED** for stream input flags).

**c. Resume.** `gemini --resume latest|<index>|<UUID>`, `--list-sessions`; sessions stored at `~/.gemini/tmp/<project_hash>/chats/`, project-scoped (https://raw.githubusercontent.com/google-gemini/gemini-cli/main/docs/cli/session-management.md). ACP `loadSession`.

**d. Usage.** Headless `json` output: `stats.models.<m>.tokens {prompt, candidates, total, cached, thoughts, tool}`, `stats.models.<m>.api {totalRequests,totalErrors,totalLatencyMs}`, tools and files stats; `stream-json` `result` event carries aggregated stats. No cost. `/stats model` in TUI. ACP usage reporting: **UNVERIFIED**.

**e. Limit / auth signals.** Exit codes: 0 ok, 1 general/API failure, 42 input error, 53 turn limit. JSON mode `error:{type,message,code?}`. Quota-exhausted error text and reset time: **UNVERIFIED** (quota page defers to Gemini API docs). Daily caps documented: 1,000 req (Code Assist individuals), 250 (unpaid API key) (quota-and-pricing doc).

**f. Storage / profiles.** `~/.gemini/` (`settings.json`, `tmp/`...). **`GEMINI_CLI_HOME`** sets root; CLI creates `.gemini` inside it (PowerShell example in docs). System settings overrides `GEMINI_CLI_SYSTEM_SETTINGS_PATH`, `GEMINI_CLI_SYSTEM_DEFAULTS_PATH` (https://raw.githubusercontent.com/google-gemini/gemini-cli/main/docs/reference/configuration.md). API key: `GEMINI_API_KEY`; Vertex: `GOOGLE_API_KEY` + `GOOGLE_GENAI_USE_VERTEXAI=true`, `GOOGLE_CLOUD_PROJECT`. Where OAuth tokens are stored: **UNVERIFIED**.

**g. MCP.** `settings.json` `mcpServers.<name>`: `command/args/env/cwd` (stdio), `url` (SSE), `httpUrl` (streamable HTTP), `headers`; precedence httpUrl > url > command; use hyphens not underscores in names. `--allowed-mcp-server-names` restricts. In ACP, client supplies MCP connection details during session setup per ACP mode doc (exact field: **UNVERIFIED**). Localhost HTTP: `{"httpUrl":"http://127.0.0.1:PORT/mcp"}` in a profile-scoped settings file.

**h. Model / approval.** `-m/--model` (default `auto`; aliases `pro`, `flash`, `flash-lite`), `--approval-mode default|auto_edit|yolo|plan` (`--yolo` deprecated). Mid-session in ACP: `setSessionMode`, `unstable_setSessionModel`.

---

## 5. Google Antigravity (IDE + CLI + SDK) 

**Answer: it is not IDE-only.** Antigravity 2.0 includes a desktop app, a CLI **`agy`** (closed-source Go binary, successor to Gemini CLI), an ACP server, and a Python SDK. (Docs index: https://antigravity.google/llms.txt ; announcement https://developers.googleblog.com/en/an-important-update-transitioning-gemini-cli-to-antigravity-cli/ ; closed-source claim is from press (The Register via search), not an official page: treat as **UNVERIFIED**.)

**a. Install / Windows.** PowerShell `irm https://antigravity.google/cli/install.ps1 | iex`; CMD `curl -fsSL https://antigravity.google/cli/install.cmd -o install.cmd && install.cmd && del install.cmd`; macOS/Linux `curl -fsSL https://antigravity.google/cli/install.sh | bash`. Binary `agy`, default `C:\Users\<user>\AppData\Local\agy\bin` (https://antigravity.google/docs/getting-started). Windows installers are official; docs don't explicitly say "native Windows supported" but Windows Credential Manager is listed for sign-in. **Known bugs (GitHub issues, state today UNVERIFIED):** `agy -p` printed no stdout when piped on Windows 11, v1.0.0 (https://github.com/google-antigravity/antigravity-cli/issues/76); hang in non-TTY, v1.0.6 (https://github.com/google-antigravity/antigravity-cli/issues/318). Test piping on our target version before committing.

**b. Transport.** Best: **`agy acp`** (ACP v1, JSON-RPC stdio; server name "Antigravity ACP Server"). Flags after `acp`: `--add-dir` (repeatable), `--agent`, `--sandbox`, `--dangerously-skip-permissions`, **`--process-per-session`** (required for editor-configured HTTP MCP servers), `--ide-mcp-port`, `--login`, `--log-file`, `--disable-telemetry`. Sessions: load, resume (no replay), list, close. Permission prompts are Allow/Deny and the turn pauses; cancel abandons pending ones. (https://antigravity.google/docs/ide/extensions/acp , https://antigravity.google/docs/cli/acp)
Alternative: headless streaming `agy -p --input-format stream-json --output-format stream-json`. Output NDJSON lines keyed by `event`: `init` {cwd, tools, permission_mode, model, agent}; `step_update` {conversation_id, step_index, state ACTIVE|DONE, step_type user_input|agent_response|tool|checkpoint, text_delta, tool_name, duration_seconds, usage, tool_info{name,parameters,output,error}, subagent_info}; `result` per turn (same shape as json envelope). Input line: `{"event":"user","message":{"content":"..."}}`, text blocks only; closing stdin ends session. `control_request`/`control_response` and slash commands are rejected (exit 2), so **no in-band approval answers and no mid-session model change**; unapproved actions are soft-denied (run continues, exit 0) unless pre-allowed via `permissions.allow` rules or `--dangerously-skip-permissions` (https://antigravity.google/docs/cli/headless.md). So use ACP for interactive approvals.
SDK: Python only (`pip install google-antigravity`, `from google.antigravity import Agent`), not useful from Node (https://antigravity.google/docs/sdk/overview).

**c. Resume.** `agy -c` (most recent in cwd), `agy --conversation <id>`; each resume is a new process. ACP load/resume. Histories are directory-scoped.

**d. Usage.** Yes, tokens only: JSON envelope / `result` has `usage {input_tokens, output_tokens, thinking_tokens, cache_read_tokens, total_tokens}` (cumulative per session in stream mode); `step_update.usage` per step. No cost field. Plan quota / credits shown in TUI (`/usage`, `/credits`, statusline); programmatic exposure **UNVERIFIED** (https://antigravity.google/docs/cli/credits).

**e. Limit / auth signals.** Unauthenticated headless run exits with an `authentication required` error; ACP returns code `-32000` "Authentication required". Envelope `status`: `SUCCESS|ERROR|CANCELED|INTERRUPTED|INVALID|WAITING|RUNNING`, `error` object on failure. Quota-exhausted / rate-limit event shape and reset time: **UNVERIFIED** (docs defer to Plans page; FAQ gives none). Credit fallback setting `useG1Credits`.

**f. Storage / profiles.** Settings `~/.gemini/antigravity-cli/settings.json`; app settings `~/.gemini/config/config.json`; MCP `~/.gemini/config/mcp_config.json`; ACP logs `~/.gemini/antigravity-cli/log/acp-*.log`. Credentials in OS keyring (Windows Credential Manager) (https://antigravity.google/docs/install?tab=cli). **No documented env var to relocate the config dir; keyring storage makes multi-account isolation hard.** Whether `GEMINI_CLI_HOME` or a per-process `USERPROFILE` override works: **UNVERIFIED**. API key: `GEMINI_API_KEY` plus `modelProvider: "gemini"` in settings; also `AGY_ADC_AUTH=true`, `GOOGLE_GEMINI_BASE_URL`; ACP auth methods `oauth-personal, oauth-business, gemini-api-key, agent-platform, terminal-login`.
**Policy risk:** FAQ states "Using third-party software, tools, or services to access Antigravity is a violation of our Terms of Service"; wrapping `agy` in third-party applications and account rotation is "not supported under consumer plans"; recommends Gemini Enterprise or AI Studio API key for third-party agents (https://antigravity.google/docs/faq). A forum reply claiming process-pipe use is fine is by a non-Google user and contradicted by the FAQ (https://discuss.ai.google.dev/t/is-external-orchestration-of-antigravity-cli-headless-mode-supported-with-account-based-usage/183051). Recommend: support `agy` only with API-key/enterprise auth, or ship disabled with a warning.

**g. MCP.** Config `mcpServers` in `~/.gemini/config/mcp_config.json` (global) or `<workspace>/.agents/mcp_config.json`; stdio `{command,args,env,cwd}`; remote `{serverUrl (or url), headers}` Streamable HTTP only (no SSE, no `httpUrl`) (https://antigravity.google/docs/mcp). No per-run flag found. ACP: editor-supplied HTTP MCP requires `--process-per-session`.

**h. Model / mode.** `--model <slug>` (`agy models`), `--effort low..max`, `--agent`, `--mode accept-edits|auto|plan` (reference page) while headless page says default/auto: modes list inconsistent across pages, check `agy --help`. `--dangerously-skip-permissions`, `--sandbox`. Mid-session: not in stream-json; ACP method **UNVERIFIED**.

---

## 6. Grok (xAI official CLI: "Grok Build")

Official CLI exists: **Grok Build**, binary **`grok`**, beta (https://x.ai/cli , https://docs.x.ai/build/overview). npm package `@xai-official/grok` (Zed page runs `npx @xai-official/grok@1.0.89 agent stdio`; https://zed.dev/acp/agent/grok-build).

**a. Install / Windows.** `irm https://x.ai/cli/install.ps1 | iex` (PowerShell), `curl -fsSL https://x.ai/cli/install.sh | bash`. Docs: "On Windows, use PowerShell, Git Bash or WSL" (https://docs.x.ai/build/overview). Native PowerShell install is official; no WSL requirement stated.

**b. Transport.** Best: **`grok agent stdio`** (ACP over stdio). Documented sequence: `initialize {protocolVersion, clientCapabilities}` -> `authenticate {methodId: "xai.api_key" | "cached_token"}` -> `session/new` -> `session/prompt` (result has `stopReason`); text streams as `session/update` with `sessionUpdate:"agent_message_chunk"`, `content.text` (https://docs.x.ai/build/cli/headless-scripting). Permission request / cancel / tool-call updates: follow generic ACP, **UNVERIFIED** for Grok specifics. Headless: `grok -p "<prompt>" --output-format plain|json|streaming-json` (note: `streaming-json`, not `stream-json`); event schema **UNVERIFIED**; no documented stdin multi-turn.

**c. Resume.** `-r/--resume <id>`, `-s/--session-id <id>` (create or resume named), `-c/--continue`; `grok sessions list|search|delete`; sessions in `~/.grok/sessions`. ACP `session/load` support: **UNVERIFIED**.

**d. Usage.** `/usage` shows credit usage in TUI. Stream fields for tokens/cost: **UNVERIFIED**.

**e. Limit / auth signals.** **UNVERIFIED** (not documented; exit codes undocumented). Auth missing: example client throws "Run `grok login` first, or set XAI_API_KEY".

**f. Storage / profiles.** `~/.grok/config.toml`, `~/.grok/sessions`. Env var to relocate: **UNVERIFIED** (none documented). API key: `XAI_API_KEY` (headless doc); `grok login` (`--device-auth` for remote). A third-party guide mentioned `GROK_CODE_XAI_API_KEY`; not in official page: **UNVERIFIED**.

**g. MCP.** `~/.grok/config.toml` `[mcp_servers.<name>]` stdio `command,args,env`; HTTP `url, headers`; `startup_timeout_sec`; project scope `.grok/config.toml`; CLI `grok mcp add [--transport http] <name> <url> [--header ...] [--scope project]` (https://docs.x.ai/build/features/mcp-servers). No per-run flag documented. ACP `session/new.mcpServers`: **UNVERIFIED** for Grok.

**h. Model / permission.** `-m/--model`; startup flag `--always-approve` (alias `--yolo`), `--allow` / `--deny` rule flags; modes Ask (default), Auto, Always-approve, Plan; mid-session `/model <name>`, `/effort`, Shift+Tab / `/plan` `/auto` `/always-approve` (https://docs.x.ai/build/modes-and-commands, https://docs.x.ai/build/cli/reference). ACP equivalents: **UNVERIFIED**.

---

## 7. Kimi (Moonshot AI): Kimi Code CLI

Old `MoonshotAI/kimi-cli` (Python, `uv tool install kimi-cli`) is **archived and "no longer maintained"; existing installs will stop working**. Replacement: **Kimi Code CLI**, `github.com/MoonshotAI/kimi-code`, binary still `kimi` (https://github.com/MoonshotAI/kimi-cli , https://moonshotai.github.io/kimi-code/en/guides/migration). Old docs and the old `--wire` mode: not carried in new docs read (**UNVERIFIED** whether wire survives).

**a. Install / Windows.** PowerShell `irm https://code.kimi.com/kimi-code/install.ps1 | iex`; macOS/Linux `curl -fsSL https://code.kimi.com/kimi-code/install.sh | bash` (no Node needed; native binary). Native Windows supported but needs **Git for Windows** (uses Git Bash as shell; override `KIMI_SHELL_PATH`) (https://github.com/MoonshotAI/kimi-code).

**b. Transport.** Best: **`kimi acp`** (JSON-RPC stdio; logs to stderr and `~/.kimi-code/logs/`). `initialize` returns capabilities: `loadSession`, image + embedded-context prompts, session list/resume/close/delete/fork, additional directories (only on `session/new`), MCP http+sse forwarded, auth logout; `authMethods` includes `terminal`; `authenticate method_id='login'` returns `-32000` authRequired when no token; `session/set_mode`, `session/set_config_option` (configId `mode`, model, thinking), `session/set_model` extension. Not implemented: `providers/*`, `nes/*`, `document/*`, `elicitation/complete` (https://moonshotai.github.io/kimi-code/en/reference/kimi-acp).
Headless: `kimi -p "<prompt>" [--output-format text|stream-json]` (print mode, one-shot, default permission `auto`, rejects `--yolo/--auto/--plan`); `--input-format stream-json` and event schema **not documented** (**UNVERIFIED**) (https://moonshotai.github.io/kimi-code/en/reference/kimi-command).

**c. Resume.** `kimi --session <id>` (alias `-r/--resume`), `kimi --continue`; ACP `session/load` (replays) / `session/resume` (no replay).

**d. Usage.** **UNVERIFIED** (sessions page doesn't describe context-usage reporting; CLI auto-compacts near window limit).

**e. Limit / auth signals.** ACP `-32000` authRequired / `-32602` unknown method id. Rate-limit / quota shapes **UNVERIFIED**. `KIMI_CODE_INFINITE_RETRY` env var exists (behavior not read).

**f. Storage / profiles.** Data root `~/.kimi-code` (`C:\Users\<name>\.kimi-code`): `config.toml`, `tui.toml`, `mcp.json`, `credentials/<name>.json`, `credentials/mcp/`, `sessions/<workspaceId>/<sessionId>/` (`state.json`, `agents/*/wire.jsonl`), `session_index.jsonl`, logs. **`KIMI_CODE_HOME`** relocates everything (credentials, sessions, logs, config); instances sharing the path share credentials (https://moonshotai.github.io/kimi-code/en/configuration/data-locations.html , .../env-vars.html). API keys: shell vars are **not** read automatically; put `api_key` or `api_key_env` in `config.toml` provider entry, or `[providers.<name>.env] KIMI_API_KEY`; `KIMI_MODEL_NAME` + `KIMI_MODEL_API_KEY` for an in-memory temporary model.

**g. MCP.** `~/.kimi-code/mcp.json` (user) or `.kimi-code/mcp.json` (project; needs trusted workspace; `KIMI_CODE_TRUST_WORKSPACE` env for headless). ACP `session/new` / `session/load` `mcpServers` of type http, stdio, sse are converted (ACP-type entries dropped) (https://moonshotai.github.io/kimi-code/en/reference/kimi-acp). `--mcp-config-file` flag: not documented (old CLI had it; **UNVERIFIED**).

**h. Model / mode.** `-m/--model <alias>`; modes `--yolo` ("Ask When Needed"), `--auto` ("Never Ask"), `--plan`; resuming with these overrides saved mode. Mid-session via ACP `session/set_mode` / `set_config_option`.

---

## Summary table

| CLI | Recommended transport (exact) | Resume | Usage in stream | Limit signal | Profile env var | MCP injection |
|---|---|---|---|---|---|---|
| Claude Code | Agent SDK `@anthropic-ai/claude-agent-sdk` `query()` streaming input (raw: `claude -p --input-format stream-json --output-format stream-json --verbose`) | `options.resume` / `--resume <id>` | `result.total_cost_usd`, `usage`, `modelUsage` | `rate_limit_event.rate_limit_info{status,resetsAt}`; assistant `error: rate_limit/authentication_failed/billing_error/...` | `CLAUDE_CONFIG_DIR` (API key: `ANTHROPIC_API_KEY`) | `options.mcpServers` `{type:"http",url}` / `--mcp-config` (+`--strict-mcp-config`) |
| Codex | `codex app-server` (stdio JSONL JSON-RPC, no `jsonrpc` field) | `thread/resume {threadId}` | `thread/tokenUsage/updated`; `account/rateLimits/updated` | `error.codexErrorInfo` = `usageLimitExceeded` / `unauthorized`; `resetsAt` (unix s) in `account/rateLimits/*` | `CODEX_HOME` (+ `cli_auth_credentials_store=file`); key `OPENAI_API_KEY` | `[mcp_servers.x]` in `$CODEX_HOME/config.toml`; `-c` override (app-server use UNVERIFIED) |
| OpenCode | `opencode acp` (V2 HTTP `/api/*` as alternative) | ACP `session/load|resume`; `run -s <id>` | ACP usage updates (draft); HTTP UNVERIFIED | `session.retry.scheduled` (HTTP); ACP retry updates; codes UNVERIFIED | UNVERIFIED single var; `OPENCODE_CONFIG_DIR`, `OPENCODE_CONFIG`, `OPENCODE_DB` | ACP `session/new.mcpServers`; `mcp.servers` config; `OPENCODE_CONFIG_CONTENT` |
| Gemini CLI (legacy for consumers) | `gemini --acp` (headless fallback `-p --output-format stream-json`) | `--resume <UUID>`; ACP `loadSession` | headless `stats.models.*.tokens`; `result` event | exit 1 / `error` event; text+reset UNVERIFIED | `GEMINI_CLI_HOME` (key `GEMINI_API_KEY`) | `mcpServers` in settings.json (`httpUrl`); ACP client-supplied |
| Antigravity `agy` | `agy acp [--process-per-session]` (headless stream-json has no approval channel) | `--conversation <id>`; ACP load/resume | `usage` tokens in `step_update`/`result`; no cost | auth: ACP `-32000` / "authentication required"; quota shape UNVERIFIED | none documented (keyring creds) | `~/.gemini/config/mcp_config.json` or `<ws>/.agents/mcp_config.json`; ACP needs `--process-per-session` |
| Grok Build `grok` | `grok agent stdio` (ACP) | `-r <id>` / `-s <id>` / `-c`; ACP load UNVERIFIED | UNVERIFIED | UNVERIFIED | none documented (`~/.grok`); key `XAI_API_KEY` | `~/.grok/config.toml [mcp_servers]` or `grok mcp add`; ACP UNVERIFIED |
| Kimi Code `kimi` | `kimi acp` | `--session <id>`; ACP `session/load|resume` | UNVERIFIED | ACP `-32000` authRequired; quota UNVERIFIED | `KIMI_CODE_HOME` | ACP `session/new.mcpServers` (http/stdio/sse); `~/.kimi-code/mcp.json` |

---

## Open questions / could not verify

1. ACP: exact `session/request_permission` outcome payload, `session/update` union, and whether any ACP agent reports tokens/cost (OpenCode calls its usage spec a draft). Read `@agentclientprotocol/sdk` types.
2. Claude: raw-CLI control-protocol for permissions without the SDK (use SDK); `resetsAt` unit; context-window size field in `modelUsage`; Windows Credential Manager use; `CLAUDE_CODE_OAUTH_TOKEN`.
3. Codex: `thread/tokenUsage/updated` payload; whether app-server accepts `-c` / `thread/start.config` for MCP; sessions directory path; `turn/steer` params; whether usage-limit error text embeds a reset time. Generate schema with `codex app-server generate-json-schema`.
4. OpenCode: V2 stable status; Windows install story; V2 `serve` flags and exact event/message schemas; credential location and one-var relocation; usage/cost fields; rate-limit error shape.
5. Gemini CLI: Windows support statement; stream-json field names; quota error text/reset; OAuth token location. Gemini CLI long-term availability for non-enterprise users is doubtful.
6. Antigravity: ToS/FAQ forbids wrapping on consumer plans (decide policy); Windows pipe bugs #76/#318 fixed or not; quota-exhausted signal; config relocation env var; mid-session model/mode over ACP.
7. Grok Build: `streaming-json` schema; usage/cost fields; rate-limit signals; config relocation env var; ACP MCP and session/load support; beta, so flags may change.
8. Kimi Code: `--input-format stream-json` and any `wire` mode; usage reporting; rate-limit signals; `--mcp-config-file` flag.
9. ACP date: the release page showed "21 Nov" without year; assumed 2026.
10. OpenCode npm package name `@opencode/cli` and "Windows package managers not supported" were read via a summarizer; re-check on the README before scripting installs.
