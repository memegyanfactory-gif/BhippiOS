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
| Quality pass message (`[Quality pass i of N · Stage]`, was the QA pass prompt) | a user message | same | same | each pass (QP) |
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
| QA pass prompt (without the quote) | ~120 + quote ≤ 4,000 chars | ~60 + quote ≤ 800 chars; since 2026-12-26 QP: at most ~375 for a pass of one stage, ~500 for one of several, quote ≤ 800 then ≤ 400 chars (test `messages_stay_short`) |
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

## Harness plan H4 (2026-12-18): tools by relevance, re-measured

By December a project chat got **95 Bhippi tools** (game 45, computer use 13, the phone 13, apps 3,
browser 9, chats 12): ~9,130 est. tokens of schemas, ~9,680 with instructions, on every request for
agents that load schemas upfront. H4 changed that:

- **Tools by relevance** (`AllTools::split`, `crates/bhippi-mcp/src/chats.rs`;
  `crates/bhippi-mcp/src/more_tools.rs`): a project chat lists the chat tools, the browser tools
  (while allowed), `game_status` and one `more_tools` entry. Game tools are all listed in a game's
  folder (`game.json` or a plan); computer use and the app tools once the chat has used them through
  `more_tools` (from its next session on); the phone tools once used or when the project is a phone
  app (`MobileOps::relevant`). The Orchestrator lists everything it may use. Every tool stays
  callable: `more_tools {name}` returns a tool's parameters, `more_tools {name, arguments}` runs it.
- **Stable texts** (H4.4): no tool description depends on a setting (`blender_run`'s Blender
  preference moved into the game instructions); `listChanged: false` is truthful (the server sends
  no list-changed notifications; a tool switched on mid-session is reached through `more_tools`).
- **Changed guidance keeps the session** (H4.3): it opens the next user message once
  (`<bhippi-instructions>`), instead of ending the session and its prompt cache.
- `--exclude-dynamic-system-prompt-sections` for Claude Code 2.1.332+ (H4.5), the environment
  snapshot in a new session's first message (H4.7), and big tool answers in a file (H4.6).

Estimate (`cargo test -p bhippi-game --test tool_budget -- --nocapture`, every tool set on):

| Chat kind | Listed | Via `more_tools` | Schemas | Instructions | Total |
|---|---|---|---|---|---|
| Coding chat, before H4 (every tool listed) | 95 | — | 9,130 | 549 | **9,679** |
| Coding chat / sub-chat, after | 23 | 73 | 1,669 | 549 | **2,218** (−77%) |
| Phone-app chat | 36 | 60 | 2,638 | 549 | 3,187 |
| Game chat (game folder) | 67 | 29 | 6,856 | 549 | 7,405 |
| Orchestrator | 56 | 44 | 4,130 | 773 | 4,903 |

Real tokens (Claude Code 2.1.352, Haiku, `claude -p "Reply with just OK." --model haiku
--output-format json --no-session-persistence --strict-mcp-config --setting-sources project` in an
empty folder, with `tools/token-audit/stub_mcp.py` serving the dumps of
`BHIPPI_DUMP_TOOLS=<dir> cargo test -p bhippi-game --test tool_budget`; six runs, $0.036 in all).
Input = `input_tokens + cache_creation_input_tokens + cache_read_input_tokens`; each run minus the
same run with an empty MCP config:

| Run | Baseline (no MCP) | Before H4 (95 tools) | After H4 (23 tools) | Change |
|---|---|---|---|---|
| Tool search on (Bhippi's default for Claude) | 26,287 | +2,176 | +1,098 | **−50%** |
| Schemas upfront (`ENABLE_TOOL_SEARCH=false`, Codex/ACP-style) | 45,307 | +16,559 | +3,800 | **−77%** |

The baselines are much larger than in November (4,220) because Claude Code 2.1.352 itself now
defers many built-in tools and adds `ToolSearch` whatever the MCP servers; with tool search off it
loads all of them upfront. So the November "+1.1k for ToolSearch" is now in the baseline, and the
+1,098 above is Bhippi's own part (names + server instructions).

The coding chat's server instructions (549 est.) still carry the computer-use safety rules while
computer use is allowed for chats, even when its tools are unlisted: they apply to calls through
`more_tools` too, so they were kept on purpose.

Guards: `tool_budget::every_tool_a_chat_gets_fits_the_budget` (coding chat ≤ 24 tools and ≤ 2,300
est. tokens with every set on), `chats::tests::token_budget_per_chat_kind` (chat, browser,
computer and app tools, ≤ 1,900), `agent::listing_tests` (game tools outside a game ≤ 200).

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
- A new tool set lists only what a plain chat needs and reports the rest through
  `ToolSet::unlisted`, so `more_tools` reaches it (H4.1); its descriptions never depend on a
  setting (H4.4).

## Not done (options)

- ~~`--exclude-dynamic-system-prompt-sections`~~: done in H4.5 (passed when `claude --version`
  is 2.1.332 or newer).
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

## Compaction size (2026-12-21)

Changed on 2026-12-26 (owner: "it should be dynamic"): the size follows the model again, because busy
chats compacted every few minutes at 120k. See U37.4 in `docs/ui-fixes-plan.md`.

The owner asked to cut token use by about half. What Bhippi adds to each request (tools, guidance)
is about 1.1k tokens with tool search on, so it was not where the tokens went.

Measured from the app's own `turn_metrics` table (read-only), last 7 days:

| Agent | Turns | Context tokens read (cache) | Output | Tool calls |
|---|---|---|---|---|
| Claude | 276 | 1,153.5M | 5.6M | 8,412 |
| Codex | 20 | 105.6M | 0.4M | 1,212 |

Each tool call is a request that reads the whole conversation again: about 30 a turn, so a turn
read 4.2M tokens on average. Requests by context size: under 100k 3,015 (172M tokens),
100–200k 4,452 (650M), 200–400k 1,173 (298M), over 400k 48 (36M); 133k on average.

Why so large: Bhippi's 400k limit never reached Claude chats. It was set on Bhippi's own
environment only when `~/.claude/settings.json` named no window, and that file names 1,000,000
for Opus and most models ("auto" for Fable). Chats use an account's `CLAUDE_CONFIG_DIR`, which
has no settings file, so they had no limit.

Simulated on the same turns (context grows from a 30k base and is reset at the compaction point;
a rough model from per-turn averages that leaves out the cost of each summary):

| Compacts near | Context tokens | Fewer |
|---|---|---|
| no limit (now) | 1,156M | — |
| 400k | 1,139M | 1.01× |
| 200k | 932M | 1.24× |
| 150k | 714M | 1.62× |
| 120k | 619M | 1.87× |
| 105k | 511M | 2.26× |

Chosen: a 120,000 window (`AUTO_COMPACT_TOKENS`). Claude Code takes at least 100,000 and compacts
a little below the window, so chats compact near 105k: about 2.2× fewer context tokens. Codex
gets the same number as its compaction point. Cost: long tasks are summarised more often; the
working notes (harness H3.1) keep their facts. A user can still choose a size per model with
`/autocompact` in a chat, which Bhippi then leaves alone.

The model also matters: in the same week Fable 5.2 cost about $7.2 per million context tokens
read and Opus about $2.1 (from `cost_usd`), so the same work on Opus costs about a third.

To check after the release: run `D:/bt/tools/tok.py`-style totals on the next 7 days and compare
the average context per request (133k before) [unverified].

## The browser's new tools (U43, 2026-12-27)

(2026-12-29: joined with the mouse, keys and tab tools of 0.1.46; what `browser_act` did went into
`browser_click`, `browser_type`, `browser_tabs` and `browser_snapshot`'s `wait_for`.)

`browser_read_text` learned formats, `find`, paging and several pages at once, and
`browser_extract`, `browser_act` and `browser_network` are new. The two rare ones,
`browser_extract` and `browser_network`, are not listed at first: a chat reaches them through
`more_tools`, and they are listed once used. Measured with `cargo test -p bhippi-mcp token_budget
-- --nocapture` and `cargo test -p bhippi-game --test tool_budget -- --nocapture`:

- Coding chat: 23 tools, 2,293 est. tokens in all (limits 24 and 2,300, unchanged).
- Project chat, Bhippi's own part: schemas 1,663 + instructions 270 = 1,933.
  `PROJECT_CHAT_BUDGET` went from 1,900 to 1,950 on purpose.

`find`, `items` and `extract` return the wanted part of a page instead of all its text.
