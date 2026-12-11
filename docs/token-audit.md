# Token audit: what Bhippi adds to every agent request

Written 2026-11-29. Goal: Bhippi's own overhead per model request as low as Claude Code's, without
losing features. Everything below is **on top of** what each CLI sends by itself (its own system
prompt, built-in tools, CLAUDE.md, history).

## How it was measured

- **Estimate** (`bhippi_mcp::budget`): characters / 4 of the JSON an API request carries per tool
  (`name`, `description`, `input_schema`) and of the server instructions. Run
  `cargo test -p bhippi-mcp token_budget -- --nocapture` for the current numbers; set
  `BHIPPI_DUMP_TOOLS=<dir>` to dump each chat kind's tool list and instructions as JSON.
  chars/4 under-counts JSON schemas: the real Claude tokenizer gave about **1.6–2×** the estimate
  (see below). It is consistent, so it is what the regression test uses.
- **Real** (Claude Code 2.1.332, Haiku, once, total ≈ $0.006): `claude -p "Reply with just OK."
  --model haiku --output-format json --no-session-persistence --strict-mcp-config
  --setting-sources project` in an empty scratch folder, with a stub stdio MCP server that serves
  the dumped project-chat tool list and instructions (before and after this change). No user chat
  or session was used. Input = `input_tokens + cache_creation_input_tokens +
  cache_read_input_tokens`.

## What Bhippi sends, per agent and chat kind

| Item | Claude Code | Codex | ACP agents (Gemini, Kimi, Grok, OpenCode…) | When |
|---|---|---|---|---|
| Bhippi MCP server (`bhippi`, `crates/bhippi-mcp`): tool names + descriptions + JSON schemas | names only, schemas behind tool search (deferred) | **full schemas every request** | **full schemas every request** | every request |
| MCP server `instructions` (server line + sub-chat guide / Orchestrator preamble + browser + computer rules) | in the system prompt, every request (cached) | depends on Codex version | depends on agent | every request |
| `PLAN_GUIDANCE` | `--append-system-prompt` (system prompt, cached) | not sent (native `update_plan`) | `<bhippi-instructions>` once, in a new session's first prompt | every request (Claude) / once (ACP) |
| Orchestrator `<bhippi-context>` (persona, spoken format, memories ≤ 1,500 tok) | prepended to the user message | same | same | only when its hash changes (new session, memories, personality) |
| Handoff brief / "Continuing an earlier conversation" / account-switch continuation | first user message of the new session | same | same | once, then part of history |
| QA pass prompt (`[QA pass i of N]`) | a user message | same | same | each QA pass |
| `--allowedTools` | CLI permission rules, **not sent to the model** | — | — | — |
| Timestamps / random ids in system text | none (the prompt is stable, so prompt caching hits) | none | none | — |

Chat kinds: a **project chat** and a **sub-chat** get the same server (handoff, sub-chat tools,
browser tools while Settings › Browser allows agents). The **Orchestrator** gets handoff,
`subchat_wait`/`subchat_list`, the ten orchestration tools, the browser tools and, when computer
use is on, the six computer tools. Computer tools never reach project chats.

## Biggest items (before)

1. **Tool schemas** in project chats: 16 tools, ~2,400 est. tokens. Largest: `subchat_spawn` 413,
   `handoff_create` 310, `browser_network` 228, `subchat_wait` 195. Codex and ACP agents pay all
   of it on every request.
2. **Computer tools** (Orchestrator): ~1,580 est. tokens, because the full safety rules (~120
   tokens) were appended to **each** of the six descriptions and also sat in the instructions.
3. **Sub-chat guide** as server instructions in every project chat: ~525 est. tokens (a seven-step
   essay), on every Claude request.
4. **Orchestrator preamble**: ~530 est. tokens, listing every tool (already in the tool list) and
   repeating the `<say>` spoken-reply rules that `<bhippi-context>` also carries.
5. **Browser "untrusted data" note** repeated in five descriptions plus the instructions; the tab
   parameter's 20-word description repeated in eight tools.
6. The base server instructions always described the browser, even with browser tools off.
7. Sub-chat reading tools (`subchat_wait/status/result/list`) listed even with sub-chats switched
   off and no sub-chats to read; `subchat_status`/`subchat_result` duplicated `chat_status`/
   `chat_result` for the Orchestrator.
8. One-off texts: QA prompts quoted up to 4,000 characters of the request (already in context);
   the account-switch continuation carried up to 24,000 characters (~6k tokens) into history.

## Before → after

Estimated tokens (chars/4) per request from Bhippi's MCP server:

| Chat kind | Tools | Schemas | Instructions | Total (all upfront: Codex/ACP) | Claude with tool search (names + instructions) |
|---|---|---|---|---|---|
| Project chat, before | 16 | 2,416 | 649 | **3,065** | ~774 |
| Project chat, after | 16 | 1,255 | 210 | **1,465** (−52%) | ~335 (−57%) |
| Sub-chat, before / after | 16 | 2,416 → 1,255 | 649 → 210 | 3,065 → 1,465 | ~774 → ~335 |
| Project chat, sub-chats off, after (plus the browser tools when on) | 1 | ~45 | ~20 | ~65 (was ~900) | — |
| Orchestrator, before (computer on) | 30 | 4,335 | 836 | **5,171** | ~1,066 |
| Orchestrator, after (computer on) | 28 | 1,862 | 456 | **2,318** (−55%) | ~670 |

Real Claude Code numbers (project chat, Haiku, input tokens added over the same run with no MCP
server, 4,220 tokens):

| Run | Before | After | Change |
|---|---|---|---|
| Schemas upfront (`ENABLE_TOOL_SEARCH=false`, what Codex/ACP-style loading costs) | +5,049 | +2,986 | **−41%** |
| Tool search on (Bhippi's default now) | +2,111 | +1,565 | **−26%** |

With tool search on, about 1.1k of the remaining +1,565 is Claude Code's own `ToolSearch` tool,
which the CLI adds whenever any MCP server has deferred tools; Bhippi's part (names +
instructions) is ~450 real tokens. An empty MCP server adds nothing measurable (+4).

Other per-request text:

| Item | Before | After |
|---|---|---|
| `PLAN_GUIDANCE` (Claude system prompt) | ~65 | ~40 |
| QA pass prompt (without the quote) | ~120 + quote ≤ 4,000 chars | ~60 + quote ≤ 800 chars |
| Account-switch continuation (once) | ≤ 24,000 chars | ≤ 12,000 chars (replies ≤ 2,500 each) |
| Orchestrator preamble | ~530 | ~245 |

## What changed

- **Tool search pinned on for Claude** (`crates/bhippi-adapters/src/claude/mod.rs`): Bhippi sets
  `ENABLE_TOOL_SEARCH=true` for the CLI unless the user (or the account env) already set it. Recent
  CLIs defer by default; older ones used an `auto` threshold under which our small tool set would
  load upfront. The CLI itself falls back to upfront loading where search is unsupported (models
  before Opus/Sonnet 4, some gateways, Foundry on Azure), so there is nothing to break.
- **Every tool description and parameter cut to the essentials** (`chats.rs`, `tools.rs`,
  `computer.rs`), names and behaviour unchanged. Empty `required` arrays are left out
  (`rpc::tool_def`, shared by all three tool sets).
- **Said once, in the server instructions, not per tool**: the computer-use safety rules
  (`computer::RULES`), the browser's untrusted-content / site-permission / download rules
  (`tools::INSTRUCTIONS`, only while browser tools are on).
- **Sub-chat guide** (`bhippi_core::subchats::guide`) from ~525 to ~155 tokens, same rules
  (independent parts only, standalone briefs, cheaper models, worktrees, wait don't poll, one
  summary).
- **Orchestrator preamble** (`bhippi_core::orchestrator::PREAMBLE`) from ~530 to ~245 tokens: no
  tool catalogue, no duplicate spoken-reply rules (the `<bhippi-context>` block has them and is
  sent with the first message of every session).
- **Gating**: project chats with sub-chats off get only `handoff_create` (the reading tools return
  when the chat still has sub-chats); the Orchestrator no longer lists `subchat_status` /
  `subchat_result` (it has `chat_status` / `chat_result`; the calls still work). Computer tools
  stay Orchestrator-only and only while computer use is on; browser tools only while Settings ›
  Browser allows agents.
- `PLAN_GUIDANCE`, QA prompt and the account-switch continuation shortened (above).
- **Regression guard**: `chats::tests::token_budget_per_chat_kind` fails when a project chat's
  Bhippi tools + instructions pass `PROJECT_CHAT_BUDGET` (1,600 est. tokens; now 1,465, so about
  135 tokens of headroom for the coming `peers` tool).
- **U12 (2026-12-11), chat awareness**: every project chat now also lists the read-only
  `chat_list`, `chat_status`, `chat_result` and `app_state` and one awareness rule in its server
  instructions: 1,650 → 1,858 est. tokens, so `PROJECT_CHAT_BUDGET` went from 1,700 to 1,900 on
  purpose (`cargo test -p bhippi-mcp token_budget -- --nocapture`). The standing "what is open"
  line goes at the end of a user message, never in system text, and only when it changed since
  the session last heard it (`chats_suffix` in `bhippi-core`), so the prompt cache prefix stays
  stable.

Checked and already fine: the `<bhippi-context>` block is only re-sent when its content hash
changes (`brain_prefix`); handoff briefs and the "earlier conversation" summary are one-off first
messages; ACP guidance goes once per new session; nothing time- or id-dependent is in any system
text, so Claude's prompt cache prefix stays stable across turns (Claude Code also snapshots the
system prompt per conversation, `--system-prompt-snapshot`, on by default).

## How new tools should be shaped (for the `peers` and app-launch / computer-use helpers)

- Build them with `rpc::tool_def`; one short sentence of description (≤ ~15 words), parameters
  without descriptions unless the name is not self-explanatory, defaults as "Default: X.".
- Shared rules and when-to-use guidance go into the tool set's `instructions()` (server
  instructions, sent once per session), never repeated per tool and never into per-turn text.
  Keep a guidance line ≤ ~25 words.
- Gate by settings in `list()` (return nothing when off) and keep the `call()` refusal for direct
  calls, like `ComputerTools`. App launch / computer use: Orchestrator-only (or behind its own
  setting), sharing `computer::RULES`.
- The `peers` tool in project chats counts against `PROJECT_CHAT_BUDGET`; if it cannot fit, trim
  elsewhere rather than raising the budget.

## Not done (options)

- `--exclude-dynamic-system-prompt-sections` (moves cwd/git status from Claude's system prompt
  into the first user message, so the system prompt prefix is shared across chats in different
  projects): same total tokens, better cache sharing, but needs a CLI version check first (older
  CLIs reject unknown flags).
- `--strict-mcp-config` would drop the user's own MCP servers from `~/.claude.json`; that is the
  user's choice, not Bhippi overhead, so it is not passed.
- Codex: per-server `enabled_tools` / `disabled_tools` exist, and newer Codex versions defer MCP
  tools behind tool search when the model supports it; Bhippi already filters tools per caller on
  the server side, so nothing extra is needed.

## Sources

- Claude Code MCP docs, "Scale with MCP tool search" / "Configure tool search" (`ENABLE_TOOL_SEARCH`
  values, defaults, `alwaysLoad`, 4,096-char instruction cut-off): https://code.claude.com/docs/en/mcp
- Claude Code costs, "Reduce MCP server overhead" (tool definitions deferred by default; only
  names and server instructions in context): https://code.claude.com/docs/en/costs
- `claude --help` of 2.1.332 (`--exclude-dynamic-system-prompt-sections`,
  `--system-prompt-snapshot`, `--strict-mcp-config`, `--tools`).
- Codex MCP config (`enabled_tools`, `disabled_tools`): https://developers.openai.com/codex/mcp ;
  Codex tool search by default (third-party, unverified):
  https://codex.danielvaughan.com/2026/06/25/codex-cli-mcp-tool-search-default-livemcpbench-retrieval-bottleneck-scalable-discovery/
