//! Made-up turns for the smoke run's screenshots of the activity lines,
//! step rows and the task card, shaped like Claude Code's own events (tool
//! inputs as JSON, commands with descriptions, thinking between replies).
//! In memory only: nothing is sent or stored.

use bhippi_protocol::qp::{QpPause, QpState, QpView};
use bhippi_protocol::{AgentEvent, ChatStatus, PlanItem, PlanItemStatus, ToolKind};
use serde_json::json;

/// Events with the time each happened (Unix ms).
pub type Timed = Vec<(AgentEvent, i64)>;

/// A finished turn that ran Blender headless (a CPU render) and ImageMagick
/// through Bhippi's app tools. The outputs are made up; nothing runs.
pub fn apps_turn(now: i64) -> Timed {
    let t0 = now - 3 * 60_000;
    let s = 1_000;
    let render = "Blender exited with code 0 after 41.8 s.\n\
Command: blender.exe -b D:\\Projects\\Atlas\\logo.blend -noaudio --python-exit-code 1 -P C:\\Users\\me\\AppData\\Roaming\\BhippiOS\\app-runs\\20261129-101502-blender\\bhippi_cpu_only.py -o D:\\Projects\\Atlas\\renders\\logo_#### -f 1 -- --cycles-device CPU\n\
Output files:\n  D:\\Projects\\Atlas\\renders\\logo_0001.png\n\
Full output: C:\\Users\\me\\AppData\\Roaming\\BhippiOS\\app-runs\\20261129-101502-blender\\stdout.txt and stderr.txt\n\
stdout (end):\n\
Fra:1 Mem:212.40M (Peak 240.11M) | Time:00:38.20 | Sample 128/128\n\
Fra:1 Mem:212.40M (Peak 240.11M) | Time:00:39.71 | Finished\n\
Saved: 'D:\\Projects\\Atlas\\renders\\logo_0001.png'\n\
 Time: 00:41.02 (Saving: 00:00.21)\n\
Blender quit";
    let webp = "ImageMagick exited with code 0 after 1.3 s.\n\
Command: magick.exe D:\\Projects\\Atlas\\renders\\logo_0001.png -resize 50% -quality 90 D:\\Projects\\Atlas\\renders\\logo.webp\n\
Output files:\n  D:\\Projects\\Atlas\\renders\\logo.webp";
    vec![
        (
            user(
                "p-u",
                "Render the logo scene at 1080p and give me a half-size WebP of it for the site.",
            ),
            t0,
        ),
        (status(ChatStatus::Running), t0),
        (
            tool("p-l", ToolKind::Mcp, "bhippi: apps_list", json!({ "query": "blender" })),
            t0 + 2 * s,
        ),
        (
            end(
                "p-l",
                true,
                "Blender | C:\\Program Files\\Blender Foundation\\Blender 4.2\\blender.exe | headless: blender\nblender: file=.blend, script=.py, args (-o, -f 1, -a; after -- for the script); CPU only",
            ),
            t0 + 3 * s,
        ),
        (
            say("p-a1", "Blender 4.2 is installed. Rendering frame 1 headless, on the CPU:"),
            t0 + 4 * s,
        ),
        (
            tool(
                "p-b",
                ToolKind::Mcp,
                "bhippi: app_run_headless",
                json!({
                    "app": "blender",
                    "file": "D:\\Projects\\Atlas\\logo.blend",
                    "args": ["-o", "D:\\Projects\\Atlas\\renders\\logo_####", "-f", "1"],
                    "out_dir": "D:\\Projects\\Atlas\\renders"
                }),
            ),
            t0 + 5 * s,
        ),
        (end("p-b", true, render), t0 + 47 * s),
        (
            tool(
                "p-m",
                ToolKind::Mcp,
                "bhippi: app_run_headless",
                json!({
                    "app": "magick",
                    "file": "D:\\Projects\\Atlas\\renders\\logo_0001.png",
                    "args": ["-resize", "50%", "-quality", "90", "D:\\Projects\\Atlas\\renders\\logo.webp"]
                }),
            ),
            t0 + 49 * s,
        ),
        (end("p-m", true, webp), t0 + 51 * s),
        (
            say(
                "p-a2",
                "Done. Blender rendered `renders/logo_0001.png` (1920×1080, 128 samples on the CPU, 42 s), and ImageMagick made the half-size `renders/logo.webp` for the site.",
            ),
            t0 + 53 * s,
        ),
        (
            AgentEvent::TurnSummary {
                detail: "rendered logo_0001.png on the CPU; logo.webp at half size".into(),
                needs_action: None,
            },
            t0 + 53 * s,
        ),
        (status(ChatStatus::Done), t0 + 53 * s),
    ]
}

/// The keys that open the apps turn and its Blender run.
pub fn apps_open_keys() -> Vec<String> {
    vec!["group:p-l".into(), "group:p-b".into(), "tool:p-b".into()]
}

/// A turn using the computer that the user stopped by moving the mouse:
/// the "Stopped: you moved the mouse" notice and the refused next call.
pub fn computer_stopped_turn(now: i64) -> Timed {
    let t0 = now - 90_000;
    let s = 1_000;
    let refused = "The user stopped computer use (you moved the mouse). It stays off for this \
                   chat until they allow it again; do not retry. Tell the user what is left.";
    vec![
        (user("q-u", "Open Paint and draw a green circle in the middle."), t0),
        (status(ChatStatus::Running), t0),
        (tool("q-l", ToolKind::Mcp, "bhippi: app_launch", json!({ "app": "mspaint" })), t0 + 2 * s),
        (end("q-l", true, "Started Paint (pid 18244)."), t0 + 3 * s),
        (tool("q-s", ToolKind::Mcp, "bhippi: computer_screenshot", json!({})), t0 + 5 * s),
        (
            end(
                "q-s",
                true,
                "Screenshot 1280x720 of the primary monitor. In front: \"Untitled - Paint\" (mspaint.exe, on the allow-list).",
            ),
            t0 + 6 * s,
        ),
        (
            tool("q-c", ToolKind::Mcp, "bhippi: computer_click", json!({ "x": 214, "y": 88 })),
            t0 + 8 * s,
        ),
        (end("q-c", true, "Clicked (214, 88) in \"Untitled - Paint\"."), t0 + 9 * s),
        (AgentEvent::ComputerStopped { reason: "you moved the mouse".into() }, t0 + 11 * s),
        (
            tool("q-d", ToolKind::Mcp, "bhippi: computer_move", json!({ "x": 640, "y": 360 })),
            t0 + 12 * s,
        ),
        (end("q-d", false, refused), t0 + 12 * s),
        (
            say(
                "q-a",
                "You took the mouse back, so I stopped. Paint is open with the ellipse tool picked; what's left is drawing the circle and choosing green. Allow computer use again if you want me to finish.",
            ),
            t0 + 15 * s,
        ),
        (status(ChatStatus::Done), t0 + 15 * s),
    ]
}

/// A Codex turn reading a project: commands it asked about, answered in
/// each way (once, always, by Bypass), and one still waiting.
pub(super) fn permissions_turn(now: i64) -> Vec<(AgentEvent, i64)> {
    let s = 1_000;
    let t0 = now - 40 * s;
    let ask = |id: &str, title: &str| AgentEvent::ApprovalRequest {
        approval_id: id.into(),
        tool_call_id: None,
        kind: ToolKind::Bash,
        title: title.into(),
        detail: Some(r"in D:\Projects\OnuriManga".into()),
    };
    let cmd = |c: &str| serde_json::json!({ "command": c });
    vec![
        (user("p-u", "Make the homepage feel like a real manga site."), t0),
        (status(ChatStatus::Running), t0),
        (ask("p-1", "git status --short; Get-Content package.json"), t0 + s),
        (tool("p-t1", ToolKind::Bash, "git status --short", cmd("git status --short")), t0 + 2 * s),
        (end("p-t1", true, " M src/routes/+page.svelte"), t0 + 3 * s),
        (
            ask("p-2", "Get-ChildItem src,static -Recurse -File | Format-Table FullName,Length"),
            t0 + 4 * s,
        ),
        (
            tool(
                "p-t2",
                ToolKind::Bash,
                "Get-ChildItem src,static -Recurse -File",
                cmd("Get-ChildItem src,static -Recurse -File"),
            ),
            t0 + 5 * s,
        ),
        (end("p-t2", true, "src\\lib\\catalog.ts  4812"), t0 + 6 * s),
        (
            ask("p-3", "Get-Content src/lib/catalog.ts; Get-Content src/app.css -First 85"),
            t0 + 7 * s,
        ),
        (
            AgentEvent::ApprovalAutoAllowed {
                approval_id: "p-3".into(),
                rule: bhippi_protocol::BYPASS_RULE.into(),
            },
            t0 + 7 * s,
        ),
        (
            say(
                "p-a",
                "The catalogue uses generated SVG covers. I'll create original artwork for the 12 sample series, then build the homepage around it.",
            ),
            t0 + 9 * s,
        ),
        (
            ask(
                "p-4",
                "Get-Content C:/Users/aayus/.codex/skills/.system/imagegen/SKILL.md -First 52; Get-Command magick,python",
            ),
            t0 + 10 * s,
        ),
        (status(ChatStatus::Waiting), t0 + 10 * s),
    ]
}

/// Smoke `chat-landing`: a turn whose landing check failed (a box ticked
/// without evidence, a test run it never made), Bhippi's one follow-up, and
/// the fixed turn's check passing.
pub fn landing_turns(now: i64) -> Timed {
    use bhippi_protocol::{LandingItem, LandingKind};
    let t0 = now - 6 * 60_000;
    let s = 1_000;
    let item = |kind, ok, detail: &str| LandingItem { kind, ok, detail: detail.into() };
    vec![
        (user("l-u", "Finish H2.1 in docs/harness-plan.md and tick it."), t0),
        (status(ChatStatus::Running), t0),
        (
            tool(
                "l-e",
                ToolKind::Edit,
                "docs/harness-plan.md",
                json!({
                    "file_path": "docs/harness-plan.md",
                    "old_string": "- [ ] H2.1 Landing gate",
                    "new_string": "- [x] H2.1 Landing gate",
                }),
            ),
            t0 + 8 * s,
        ),
        (end("l-e", true, ""), t0 + 9 * s),
        (
            say(
                "l-a1",
                "Done: the gate is in `crates/bhippi-core/src/landing.rs` and H2.1 is ticked. \
                 All tests pass.",
            ),
            t0 + 20 * s,
        ),
        (status(ChatStatus::Done), t0 + 20 * s),
        (
            AgentEvent::LandingCheck {
                ok: false,
                checks: vec![
                    item(LandingKind::Files, true, "1 named file found"),
                    item(LandingKind::Build, true, "cargo check bhippi-core passed"),
                    item(
                        LandingKind::Plan,
                        false,
                        "Ticked without evidence: \"H2.1 Landing gate\"",
                    ),
                    item(
                        LandingKind::Claims,
                        false,
                        "Reply claims a test run, but no tool call made it",
                    ),
                ],
            },
            t0 + 24 * s,
        ),
        (
            user(
                "l-f",
                "[Landing check] Bhippi checked your last turn by code and found:\n\
                 - Plan boxes: Ticked without evidence\n- Claims: no test run",
            ),
            t0 + 25 * s,
        ),
        (status(ChatStatus::Running), t0 + 25 * s),
        (
            tool(
                "l-t",
                ToolKind::Bash,
                "cargo test -p bhippi-core landing",
                json!({ "command": "cargo test -p bhippi-core landing" }),
            ),
            t0 + 30 * s,
        ),
        (end("l-t", true, "test result: ok. 11 passed; 0 failed"), t0 + 70 * s),
        (
            say(
                "l-a2",
                "Fixed: ran the tests (11 passed) and wrote the test name after the H2.1 box.",
            ),
            t0 + 80 * s,
        ),
        (status(ChatStatus::Done), t0 + 80 * s),
        (
            AgentEvent::LandingCheck {
                ok: true,
                checks: vec![item(LandingKind::Claims, true, "test run found in tool calls")],
            },
            t0 + 82 * s,
        ),
    ]
}

fn user(id: &str, text: &str) -> AgentEvent {
    AgentEvent::UserMessage { message_id: id.into(), text: text.into(), files: Vec::new() }
}

fn status(status: ChatStatus) -> AgentEvent {
    AgentEvent::Status { status }
}

fn think(id: &str, text: &str) -> AgentEvent {
    AgentEvent::ThinkingDelta { message_id: id.into(), text: text.into() }
}

fn say(id: &str, text: &str) -> AgentEvent {
    AgentEvent::MessageDone { message_id: id.into(), text: text.into() }
}

fn tool(id: &str, kind: ToolKind, title: &str, input: serde_json::Value) -> AgentEvent {
    AgentEvent::ToolStart {
        tool_call_id: id.into(),
        kind,
        title: title.into(),
        input: Some(input.to_string()),
    }
}

fn end(id: &str, ok: bool, output: &str) -> AgentEvent {
    AgentEvent::ToolEnd {
        tool_call_id: id.into(),
        ok,
        output: (!output.is_empty()).then(|| output.to_string()),
    }
}

const LOG_TAIL: &str = "2026-11-28 09:41:02 hook: PostToolUse matched Edit\n\
2026-11-28 09:41:02 hook: reading tool_input.path\n\
2026-11-28 09:41:02 hook: field missing, skipping\n\
2026-11-28 09:41:07 hook: PostToolUse matched Write\n\
2026-11-28 09:41:07 hook: reading tool_input.path\n\
2026-11-28 09:41:07 hook: field missing, skipping\n\
2026-11-28 09:42:15 hook: PostToolUse matched Edit\n\
2026-11-28 09:42:15 hook: reading tool_input.path\n\
2026-11-28 09:42:15 hook: field missing, skipping\n\
2026-11-28 09:43:30 hook: PostToolUse matched MultiEdit\n\
2026-11-28 09:43:30 hook: reading tool_input.path\n\
2026-11-28 09:43:30 hook: field missing, skipping\n\
2026-11-28 09:44:01 hook: session ended\n\
2026-11-28 09:44:01 hook: 4 events, 0 handled\n\
2026-11-28 09:44:01 hook: exit 0";

/// The first steps of the hook-fix turn: thinking, a reply, a command, a
/// read, a search, another reply and an edit. `t0` is the turn's start.
fn hook_turn_start(t0: i64) -> Timed {
    let s = 1_000;
    vec![
        (user("x-u", "The format hook isn't firing after edits. Find out why and fix it."), t0),
        (status(ChatStatus::Running), t0),
        (
            think("x-t1", "The hook runs on PostToolUse. Its log should say whether it matched."),
            t0 + 2 * s,
        ),
        (say("x-a1", "I'll check the newest hook log first."), t0 + 4 * s),
        (
            tool(
                "x-b1",
                ToolKind::Bash,
                "ls -t ~/.claude/logs | head -1 | xargs tail -15",
                json!({
                    "command": "ls -t ~/.claude/logs | head -1 | xargs tail -15",
                    "description": "Find newest log file and show its tail"
                }),
            ),
            t0 + 5 * s,
        ),
        (end("x-b1", true, LOG_TAIL), t0 + 7 * s),
        (
            tool(
                "x-r1",
                ToolKind::Read,
                "Read D:\\Projects\\tools\\src\\hook.rs",
                json!({ "file_path": "D:\\Projects\\tools\\src\\hook.rs" }),
            ),
            t0 + 8 * s,
        ),
        (
            end(
                "x-r1",
                true,
                "fn handle(event: &Value) {\n    let path = event[\"tool_input\"][\"path\"].as_str();\n}",
            ),
            t0 + 9 * s,
        ),
        (
            tool(
                "x-g1",
                ToolKind::Search,
                "Search for tool_input",
                json!({ "pattern": "tool_input", "output_mode": "content" }),
            ),
            t0 + 10 * s,
        ),
        (
            end("x-g1", true, "src/hook.rs:14:    let path = event[\"tool_input\"][\"path\"]"),
            t0 + 11 * s,
        ),
        (
            think("x-t2", "Claude Code sends file_path, not path. One field name to change."),
            t0 + 12 * s,
        ),
        (
            say(
                "x-a2",
                "The hook reads `tool_input.path`, but edits send `file_path`, so every event is skipped. Now the edit:",
            ),
            t0 + 15 * s,
        ),
        (
            tool(
                "x-e1",
                ToolKind::Edit,
                "Edit D:\\Projects\\tools\\src\\hook.rs",
                json!({
                    "file_path": "D:\\Projects\\tools\\src\\hook.rs",
                    "old_string": "    let path = event[\"tool_input\"][\"path\"].as_str();\n    let Some(path) = path else { return };",
                    "new_string": "    let input = &event[\"tool_input\"];\n    // Edit, Write and MultiEdit send file_path.\n    let path = input[\"file_path\"].as_str().or(input[\"path\"].as_str());\n    let Some(path) = path else {\n        log::debug!(\"no file in {input}\");\n        return;\n    };"
                }),
            ),
            t0 + 17 * s,
        ),
        (end("x-e1", true, ""), t0 + 18 * s),
    ]
}

/// A turn still running: its replies and finished step groups, and a test
/// command under way (the live line says "Running the hook tests").
pub fn running_turn(now: i64) -> Timed {
    let t0 = now - 6 * 60_000 - 43_000;
    let mut events = hook_turn_start(t0);
    events.extend([
        (
            tool(
                "x-b2",
                ToolKind::Bash,
                "cargo test -p tools hook",
                json!({ "command": "cargo test -p tools hook", "description": "Run the hook tests" }),
            ),
            now - 9_000,
        ),
        (AgentEvent::Activity { text: Some("Running the hook tests".into()) }, now - 8_500),
        // Typed while it works: sent into the turn, not read yet.
        (user("x-u2", "Also cover MultiEdit in the tests."), now - 3_000),
        (
            AgentEvent::Usage {
                input_tokens: Some(48_000),
                output_tokens: Some(3_100),
                cache_tokens: None,
                cost_usd: None,
                context_used: Some(51_000),
                context_limit: Some(200_000),
            },
            now - 8_000,
        ),
    ]);
    events
}

/// The same turn, finished: the tests ran, one failed run and a fix, and
/// the answer.
pub fn finished_turn(now: i64) -> Timed {
    let t0 = now - 4 * 60_000;
    let s = 1_000;
    let mut events = hook_turn_start(t0);
    events.extend([
        (
            tool(
                "x-b2",
                ToolKind::Bash,
                "cargo test -p tools hook",
                json!({ "command": "cargo test -p tools hook", "description": "Run the hook tests" }),
            ),
            t0 + 20 * s,
        ),
        (
            end(
                "x-b2",
                true,
                "   Compiling tools v0.3.1\n    Finished test profile in 6.2s\n     Running unittests src/lib.rs\n\nrunning 4 tests\ntest hook::reads_file_path ... ok\ntest hook::falls_back_to_path ... ok\ntest hook::skips_without_a_file ... ok\ntest hook::formats_rust_files ... ok\n\ntest result: ok. 4 passed; 0 failed",
            ),
            t0 + 31 * s,
        ),
        (
            say(
                "x-a3",
                "Fixed. The hook now reads `file_path` (and still accepts `path`), so it runs after every edit:\n\n```rust\nlet path = input[\"file_path\"].as_str().or(input[\"path\"].as_str());\n```\n\nAll 4 hook tests pass.",
            ),
            t0 + 40 * s,
        ),
        (
            AgentEvent::TurnSummary {
                detail: "hook reads file_path now; 4/4 hook tests pass".into(),
                needs_action: None,
            },
            t0 + 41 * s,
        ),
        (status(ChatStatus::Done), t0 + 41 * s),
    ]);
    events
}

/// A finished turn sent two minutes ago, for the message-action
/// screenshots; `interrupted`: the user stopped it partway.
pub fn actions_turn(now: i64, interrupted: bool) -> Timed {
    let t0 = now - 2 * 60_000 - 10_000;
    let s = 1_000;
    let mut events = vec![
        (
            user(
                "m-u",
                "Make the save button green and add a test that it shows after editing a field.",
            ),
            t0,
        ),
        (status(ChatStatus::Running), t0),
        (
            tool(
                "m-r1",
                ToolKind::Read,
                "app/src/shell/settings.rs",
                json!({ "file_path": "app/src/shell/settings.rs" }),
            ),
            t0 + 3 * s,
        ),
        (end("m-r1", true, ""), t0 + 4 * s),
        (
            tool(
                "m-e1",
                ToolKind::Edit,
                "app/src/shell/settings.rs",
                json!({ "file_path": "app/src/shell/settings.rs" }),
            ),
            t0 + 9 * s,
        ),
        (end("m-e1", true, ""), t0 + 12 * s),
    ];
    if interrupted {
        events.push((AgentEvent::TurnInterrupted, t0 + 20 * s));
    }
    events.extend([
        (
            say(
                "m-a",
                "The save button now uses the **accent green** and appears as soon as a field changes. I added `save_button_shows_after_edit` to the settings tests.",
            ),
            t0 + 24 * s,
        ),
        (status(ChatStatus::Done), t0 + 25 * s),
    ]);
    events
}

/// The keys that open the finished turn, its middle step group and the
/// command inside it, so the screenshot shows step rows and a detail.
pub fn finished_open_keys() -> Vec<String> {
    vec!["group:x-b1".into(), "tool:x-b1".into(), "group:x-e1".into()]
}

/// A running turn that keeps a task list (TodoWrite), with steps after it.
/// A turn making an image (`count` of them): the tool has run for 38 s.
pub fn image_turn(now: i64, count: u32) -> Timed {
    let t0 = now - 44_000;
    vec![
        (user("d-img-u", "Make the thumbnail for chapters 1 to 50."), t0),
        (status(ChatStatus::Running), t0),
        (
            AgentEvent::MessageDelta {
                message_id: "d-img-m".into(),
                text: "I found the narrator's artwork. I'll pair his smirk with the title and \
                       keep the text short enough to read on a phone."
                    .into(),
            },
            t0 + 4_000,
        ),
        (
            tool(
                "d-img-t",
                ToolKind::Other,
                "image_gen.generate_image",
                serde_json::json!({ "prompt": "thumbnail, chapters 1-50", "n": count }),
            ),
            now - 38_000,
        ),
    ]
}

pub fn tasks_turn(now: i64) -> Timed {
    let t0 = now - 2 * 60_000 - 5_000;
    let s = 1_000;
    let todo = |content: &str, doing: &str, status: PlanItemStatus| PlanItem {
        content: content.into(),
        status,
        active_form: Some(doing.into()),
    };
    let items = vec![
        todo(
            "Find why the format hook is skipped",
            "Finding why the format hook is skipped",
            PlanItemStatus::Completed,
        ),
        todo(
            "Read the field Claude Code sends",
            "Reading the field Claude Code sends",
            PlanItemStatus::Completed,
        ),
        todo(
            "Fix the field name in hook.rs",
            "Fixing the field name in hook.rs",
            PlanItemStatus::InProgress,
        ),
        todo(
            "Add tests for Edit, Write and MultiEdit",
            "Adding tests for Edit, Write and MultiEdit",
            PlanItemStatus::Pending,
        ),
        todo("Run the hook tests", "Running the hook tests", PlanItemStatus::Pending),
    ];
    let todos: Vec<serde_json::Value> = items
        .iter()
        .map(|i| {
            let status = match i.status {
                PlanItemStatus::Pending => "pending",
                PlanItemStatus::InProgress => "in_progress",
                PlanItemStatus::Completed => "completed",
            };
            json!({ "content": i.content, "status": status, "activeForm": i.active_form })
        })
        .collect();
    vec![
        (user("y-u", "Fix the format hook and cover it with tests."), t0),
        (status(ChatStatus::Running), t0),
        (say("y-a1", "Here is the plan:"), t0 + 3 * s),
        (tool("y-todo", ToolKind::Other, "Update the plan", json!({ "todos": todos })), t0 + 4 * s),
        (AgentEvent::PlanUpdate { items }, t0 + 4 * s),
        (end("y-todo", true, "Todos have been modified successfully"), t0 + 4 * s),
        (
            tool(
                "y-r1",
                ToolKind::Read,
                "Read D:\\Projects\\tools\\src\\hook.rs",
                json!({ "file_path": "D:\\Projects\\tools\\src\\hook.rs" }),
            ),
            t0 + 6 * s,
        ),
        (end("y-r1", true, "fn handle(event: &Value) { … }"), t0 + 7 * s),
        (
            tool(
                "y-e1",
                ToolKind::Edit,
                "Edit D:\\Projects\\tools\\src\\hook.rs",
                json!({
                    "file_path": "D:\\Projects\\tools\\src\\hook.rs",
                    "old_string": "input[\"path\"]",
                    "new_string": "input[\"file_path\"]\n        .as_str()\n        .or(input[\"path\"].as_str())"
                }),
            ),
            t0 + 9 * s,
        ),
    ]
}

fn todos_json(items: &[PlanItem]) -> serde_json::Value {
    let todos: Vec<serde_json::Value> = items
        .iter()
        .map(|i| {
            let status = match i.status {
                PlanItemStatus::Pending => "pending",
                PlanItemStatus::InProgress => "in_progress",
                PlanItemStatus::Completed => "completed",
            };
            json!({ "content": i.content, "status": status, "activeForm": i.active_form })
        })
        .collect();
    json!({ "todos": todos })
}

/// A running turn whose task list (written by the agent unasked) has its
/// third task in progress while a subagent surveys the callers.
pub fn plan_live_turn(now: i64) -> Timed {
    let t0 = now - 3 * 60_000 - 12_000;
    let s = 1_000;
    let todo = |content: &str, doing: &str, status: PlanItemStatus| PlanItem {
        content: content.into(),
        status,
        active_form: Some(doing.into()),
    };
    let plan = |third: PlanItemStatus| {
        vec![
            todo(
                "Read how settings are stored",
                "Reading how settings are stored",
                PlanItemStatus::Completed,
            ),
            todo(
                "Add the dark mode toggle",
                "Adding the dark mode toggle",
                PlanItemStatus::Completed,
            ),
            todo(
                "Update every screen that hard-codes colours",
                "Updating every screen that hard-codes colours",
                third,
            ),
            todo(
                "Remember the choice across restarts",
                "Saving the choice",
                PlanItemStatus::Pending,
            ),
            todo("Run the UI tests", "Running the UI tests", PlanItemStatus::Pending),
        ]
    };
    let mut first = plan(PlanItemStatus::Pending);
    first[1].status = PlanItemStatus::InProgress;
    let now_plan = plan(PlanItemStatus::InProgress);
    vec![
        (
            user(
                "p-u",
                "Add a dark mode toggle to settings, make every screen follow it, remember the \
                 choice, and run the UI tests.",
            ),
            t0,
        ),
        (status(ChatStatus::Running), t0),
        (say("p-a1", "I'll work through this as a task list."), t0 + 3 * s),
        (tool("p-todo1", ToolKind::Other, "Update the plan", todos_json(&first)), t0 + 4 * s),
        (AgentEvent::PlanUpdate { items: first }, t0 + 4 * s),
        (end("p-todo1", true, "Todos have been modified successfully"), t0 + 4 * s),
        (
            tool(
                "p-e1",
                ToolKind::Edit,
                "Edit D:\\Projects\\notes\\src\\settings.rs",
                json!({
                    "file_path": "D:\\Projects\\notes\\src\\settings.rs",
                    "old_string": "pub struct Settings {",
                    "new_string": "pub struct Settings {\n    pub dark_mode: bool,"
                }),
            ),
            t0 + 40 * s,
        ),
        (end("p-e1", true, ""), t0 + 41 * s),
        (tool("p-todo2", ToolKind::Other, "Update the plan", todos_json(&now_plan)), t0 + 90 * s),
        (AgentEvent::PlanUpdate { items: now_plan }, t0 + 90 * s),
        (end("p-todo2", true, "Todos have been modified successfully"), t0 + 90 * s),
        (
            say("p-a2", "The toggle works. Now finding every screen that sets its own colours."),
            t0 + 95 * s,
        ),
        (
            tool(
                "p-agent",
                ToolKind::Other,
                "Find screens with hard-coded colours",
                json!({ "description": "Find screens with hard-coded colours", "prompt": "…", "subagent_type": "Explore" }),
            ),
            t0 + 100 * s,
        ),
        (
            AgentEvent::TaskStarted {
                task_id: "p-agent".into(),
                kind: bhippi_protocol::TaskKind::Agent,
                description: "Find screens with hard-coded colours".into(),
                subagent_type: Some("Explore".into()),
                model: None,
                started_at_ms: Some(t0 + 100 * s),
                stoppable: true,
            },
            t0 + 100 * s,
        ),
    ]
}

/// The quality pass in one of its states (docs/qp-plan.md §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QpShot {
    /// The request is done, the button off.
    Off,
    /// Switched on while the agent works on the request.
    Waiting,
    /// Switched on before anything was asked.
    Empty,
    /// The third of six passes at work.
    Working,
    /// A fresh reviewer looks before the fourth pass.
    Reviewing,
    /// The user stopped the third pass.
    Paused,
    /// All six are done.
    Done,
    /// The third pass at work and the right-click menu open.
    Menu,
}

/// What the quality pass demo works on.
const QP_REQUEST: &str = "Make a realistic wooden chair for the reading corner.";

impl QpShot {
    /// The state a smoke mode's name ends with ("chat-qp-done"); the plain
    /// "chat-qp" is a pass at work.
    pub fn named(name: &str) -> Self {
        match name.strip_prefix("chat-qp").unwrap_or_default().trim_matches('-') {
            "off" => Self::Off,
            "waiting" => Self::Waiting,
            "empty" => Self::Empty,
            "review" => Self::Reviewing,
            "paused" => Self::Paused,
            "done" => Self::Done,
            "menu" => Self::Menu,
            _ => Self::Working,
        }
    }

    /// What the core says of the run.
    pub(super) fn view(self, now: i64) -> QpView {
        let view = |state, pass, stage: &str, met| QpView {
            state,
            total: 6,
            pass,
            stage: stage.into(),
            met,
            checks: 7,
            reviewer: None,
            since: now - 48_000,
        };
        match self {
            Self::Off => QpView::default(),
            Self::Waiting | Self::Empty => {
                QpView { total: 3, checks: 0, ..view(QpState::Waiting, 0, "", 0) }
            }
            Self::Working | Self::Menu => view(QpState::Working, 3, "Detail", 4),
            Self::Reviewing => QpView {
                reviewer: Some("d-reviewer".into()),
                ..view(QpState::Reviewing, 4, "Materials", 5)
            },
            Self::Paused => view(QpState::Paused(QpPause::Stopped), 3, "Detail", 4),
            Self::Done => view(QpState::Done { early: false }, 6, "Finish", 7),
        }
    }

    /// The chat up to there: the request, then the passes.
    pub(super) fn turns(self, now: i64) -> Timed {
        let s = 1_000;
        let min = 60 * s;
        let t0 = now - 14 * min;
        let mut turns: Timed = vec![
            (user("q-u", QP_REQUEST), t0),
            (status(ChatStatus::Running), t0),
            (
                tool(
                    "q-e1",
                    ToolKind::Edit,
                    "Write D:\\Projects\\reading-corner\\chair.py",
                    json!({ "file_path": "D:\\Projects\\reading-corner\\chair.py", "content": "…" }),
                ),
                t0 + 20 * s,
            ),
        ];
        match self {
            Self::Empty => return Vec::new(),
            Self::Waiting => return turns,
            _ => {}
        }
        turns.extend([
            (end("q-e1", true, ""), t0 + 21 * s),
            (
                say("q-a1", "The chair is in `models/chair.glb`: seat, back and four legs."),
                t0 + 100 * s,
            ),
            (status(ChatStatus::Done), t0 + 101 * s),
        ]);
        if self == Self::Off {
            return turns;
        }
        let ask = |pass: u32, stage: &str| {
            format!(
                "{}\nGoal: {QP_REQUEST}\nLook at the real result again, take the weakest \
                 points and lift them properly. Tick a check only with proof.",
                bhippi_protocol::qp::tag(pass, 6, stage)
            )
        };
        let mut pass = |n: u32, stage: &str, reply: &str, at: i64| {
            turns.extend([
                (user(&format!("q-p{n}"), &ask(n, stage)), at),
                (status(ChatStatus::Running), at),
                (say(&format!("q-r{n}"), reply), at + 100 * s),
                (status(ChatStatus::Done), at + 101 * s),
            ]);
        };
        pass(1, "Benchmark", QP_FIRST, t0 + 2 * min);
        pass(2, "Form", QP_SECOND, t0 + 5 * min);
        if self == Self::Done {
            pass(6, "Finish", QP_LAST, t0 + 10 * min);
            turns.push((
                AgentEvent::Harness {
                    notice: bhippi_protocol::HarnessNotice::QualityPass {
                        end: bhippi_protocol::qp::QpEnd::Finished,
                        pass: 6,
                        total: 6,
                        met: 7,
                        checks: 7,
                    },
                },
                t0 + 12 * min,
            ));
            return turns;
        }
        if self == Self::Reviewing {
            pass(3, "Detail", QP_THIRD, t0 + 8 * min);
            return turns;
        }
        let at = now - 75 * s;
        turns.extend([
            (user("q-p3", &ask(3, "Detail")), at),
            (status(ChatStatus::Running), at),
            (think("q-t3", "The seat edge still looks cut with a knife."), at + 4 * s),
            (
                tool(
                    "q-b3",
                    ToolKind::Bash,
                    "python chair.py --bake height,normal",
                    json!({
                        "command": "python chair.py --bake height,normal",
                        "description": "Baking height and normal maps",
                    }),
                ),
                at + 30 * s,
            ),
        ]);
        if self == Self::Paused {
            turns.push((end("q-b3", false, "Stopped"), at + 50 * s));
            turns.push((status(ChatStatus::Idle), at + 50 * s));
        }
        turns
    }
}

const QP_FIRST: &str = "\
Seen from four sides: it is a chair, but it looks like plastic. The seat was 4 cm too high, fixed.

**Benchmark**
- [x] Reads as a wooden chair from every side
- [x] Real sizes: seat 45 cm high, back leaning 8°
- [ ] Rounded edges that catch the light
- [ ] Wood grain with height and normal maps
- [ ] Its own material for seat, frame and joints
- [ ] Signs of use where hands and feet touch it
- [ ] Lit like a reading corner, soft shadows under it";
const QP_SECOND: &str = "\
**Before:** straight legs, sharp edges. **Now:** the legs taper and splay a little, every edge has a \
2 mm bevel. 3 of 7 checks met.";
const QP_THIRD: &str = "\
**Before:** flat colour. **Now:** grain in height and normal maps, and end grain on the cut faces. \
5 of 7 checks met.";
const QP_LAST: &str = "\
All seven checks are met, each seen in a fresh render. The chair went from a plastic block to worn \
oak: tapered legs, rounded edges, grain you can feel, a darker seat where people sit.";

/// A turn in plan mode: Claude looked around read-only and now asks to go
/// ahead with its plan (`ExitPlanMode`), the chat waiting for the user.
pub fn plan_turn(now: i64) -> Timed {
    let t0 = now - 95_000;
    let s = 1_000;
    let plan = concat!(
        "## Add a date column to the CSV import\n\n",
        "1. **Parse** the `date` field in `importer/src/row.rs` with `jiff`, accepting ",
        "`YYYY-MM-DD` and `DD.MM.YYYY`.\n",
        "2. **Store** it as a new nullable `imported_on` column (migration `0007`).\n",
        "3. **Show** it in the table view, sortable, empty rows last.\n",
        "4. **Test** both formats, a bad date (row kept, field empty) and the sort order.\n\n",
        "Files: `row.rs`, `schema.rs`, `migrations/0007_imported_on.sql`, `table.rs`.",
    );
    vec![
        (user("z-u", "Plan how to add a date column to the CSV import."), t0),
        (status(ChatStatus::Running), t0),
        (think("z-t1", "Looking at how rows are parsed and stored."), t0 + 2 * s),
        (
            tool(
                "z-r1",
                ToolKind::Read,
                "Read D:\\Projects\\ledger\\importer\\src\\row.rs",
                json!({ "file_path": "D:\\Projects\\ledger\\importer\\src\\row.rs" }),
            ),
            t0 + 5 * s,
        ),
        (end("z-r1", true, "pub struct Row { … }"), t0 + 6 * s),
        (
            tool(
                "z-g1",
                ToolKind::Search,
                "Grep imported",
                json!({ "pattern": "imported", "path": "D:\\Projects\\ledger" }),
            ),
            t0 + 8 * s,
        ),
        (end("z-g1", true, "schema.rs:14\ntable.rs:88"), t0 + 9 * s),
        (say("z-a1", "I looked at the parser, the schema and the table view."), t0 + 30 * s),
        (tool("z-exit", ToolKind::Other, "ExitPlanMode", json!({})), t0 + 31 * s),
        (
            AgentEvent::PlanApproval {
                approval_id: "z-plan".into(),
                tool_call_id: Some("z-exit".into()),
                plan: plan.into(),
            },
            t0 + 31 * s,
        ),
        (status(ChatStatus::Waiting), t0 + 31 * s),
    ]
}

/// A long reply with paragraphs and two tables (links, inline code), streamed
/// in small pieces by the `chat-streaming-table` smoke demo.
pub const STREAMED_TABLE_REPLY: &str = "I went through every model source the studio pulls \
from and checked which ones the loader can read today. Short version: the **docs** and \
the wiki cover most of it, and two sources still need the built-in loader.\n\n\
| Source | Where it lives | Notes |\n\
|---|---|---|\n\
| [docs](https://example.com/docs) | `docs/models.md` | The list the loader reads at start-up |\n\
| [wiki](https://example.com/wiki) | revenue | Kept by the studio team, updated weekly |\n\
| [Krea collection](https://example.com/krea) | `models/krea/` | Two checkpoints and a LoRA |\n\
| Civitai | `models/civitai/` | Downloaded by hand; names are not stable |\n\
| Built-in loader; legacy path | `loaders/builtin.rs` | Only for the old `.ckpt` files |\n\n\
The loader walks these in order and stops at the first match, so a stale entry in the \
docs hides a newer file further down. I'd move the Civitai folder behind the Krea one and \
drop the legacy path once the last `.ckpt` file is converted.\n\n\
Here is what each step of the conversion costs on this machine:\n\n\
| Step | Time | Disk |\n\
|---|---:|---:|\n\
| Read the checkpoint | 12 s | 6.4 GB |\n\
| Convert to safetensors | 48 s | 6.4 GB |\n\
| Verify hashes | 9 s | 0 GB |\n\
| Remove the old file | 1 s | -6.4 GB |\n\n\
After that the loader needs no special case for old files. The tests in \
`loaders/tests.rs` already cover the safetensors path, so nothing else has to change. \
If you want, I can also add a check to the start-up log that names any source the loader \
skipped, so a stale docs entry shows up right away instead of silently winning.\n\n\
One more thing: the Krea collection's LoRA is tagged for the 1.5 base, but the studio \
runs the XL base now. It still loads, but the output drifts. I'd retrain it or drop it \
from the default set.";

/// The "Used by the anime studio" table from a finished reply: long inline
/// code names in a narrow middle column, and a warning row with bold text.
pub const WIDE_TABLE_REPLY: &str = "There are no checkpoint, ControlNet or classic upscaler \
files apart from those listed below.\n\n\
**Used by the anime studio:**\n\n\
| Kind | File | Size |\n\
|---|---|---|\n\
| Video model | `minimax_h3_ref2va_pruned_int8_convrot` | 20.97 GB |\n\
| LoRA | `minimax_h3_ref2v_turbo_4step_comfyui_bf16` | 1.90 GB |\n\
| Text encoder | `qwen3vl_32b_minimax_h3_nvfp4` | 15.60 GB |\n\
| VAE | `minimax_h3_video_vae_fp16` / `minimax_h3_audio_vae_fp32` | 0.61 / 0.13 GB |\n\
| Image model | \u{26a0}\u{fe0f} `krea2_turbo_int8_convrot` **is only a partial download \
(0.45 of 11.2 GB); the studio cannot load it until the rest is fetched** | 0.45 GB |\n\
| Text encoder | `qwen3vl_4b_fp8_scaled` (for Krea 2) | 5.24 GB |\n\
| VAE | `qwen_image_vae` (for Krea 2 and AuraFlow) | 0.25 GB |\n\n\
**Used by thumbnails only:** the small `taesd` decoder.";

/// The files the file-card demo works on: path under the demo folder, the
/// text before the turn (`None`: the turn creates it) and after it.
pub const FILES: &[(&str, Option<&str>, &str)] = &[
    (
        "todo.md",
        None,
        "# Launch to-do\n\n- [x] Freeze the feature list\n- [ ] Write the release notes\n- [ ] Record the demo video\n- [ ] Check the installer on a clean PC\n- [ ] Tag v0.2.0 and publish\n\n## After launch\n\n- [ ] Answer the first bug reports\n- [ ] Plan the next sprint\n",
    ),
    (
        "src/settings.rs",
        Some(
            "/// What the user picked in Settings.\npub struct Settings {\n    pub theme: String,\n    pub font_size: f32,\n}\n\nimpl Default for Settings {\n    fn default() -> Self {\n        Self { theme: \"dark\".into(), font_size: 14.0 }\n    }\n}\n",
        ),
        "/// What the user picked in Settings.\npub struct Settings {\n    pub theme: String,\n    pub font_size: f32,\n    /// Save files by themselves after a pause.\n    pub autosave: bool,\n}\n\nimpl Default for Settings {\n    fn default() -> Self {\n        Self { theme: \"dark\".into(), font_size: 14.0, autosave: true }\n    }\n}\n",
    ),
    (
        "src/main.rs",
        Some(
            "mod settings;\n\nfn main() {\n    let settings = settings::Settings::default();\n    println!(\"theme: {}\", settings.theme);\n}\n",
        ),
        "mod settings;\n\nfn main() {\n    let settings = settings::Settings::default();\n    println!(\"theme: {}\", settings.theme);\n    if settings.autosave {\n        println!(\"autosave on\");\n    }\n}\n",
    ),
];

/// A finished turn that created `todo.md` and edited two files (Claude
/// Code's Write, MultiEdit and Edit), each followed by its `FileChanged`.
/// `dir` is the demo folder (paths are absolute in it, as Claude sends them).
pub fn files_turn(now: i64, dir: &str) -> Timed {
    let t0 = now - 3 * 60_000;
    let s = 1_000;
    let sep = if dir.contains('\\') { "\\" } else { "/" };
    let path =
        |rel: &str| format!("{}{sep}{}", dir.trim_end_matches(['/', '\\']), rel.replace('/', sep));
    let changed = |rel: &str, change| AgentEvent::FileChanged { path: path(rel), change };
    use bhippi_protocol::FileChange;
    vec![
        (
            user(
                "f-u",
                "Make a to-do list for the launch, and add an autosave setting to the app.",
            ),
            t0,
        ),
        (status(ChatStatus::Running), t0),
        (say("f-a1", "I'll write the launch list first."), t0 + 3 * s),
        (
            tool(
                "f-w1",
                ToolKind::Edit,
                &format!("Write {}", path("todo.md")),
                json!({ "file_path": path("todo.md"), "content": FILES[0].2 }),
            ),
            t0 + 5 * s,
        ),
        (
            end("f-w1", true, &format!("File created successfully at: {}", path("todo.md"))),
            t0 + 6 * s,
        ),
        (changed("todo.md", FileChange::Created), t0 + 6 * s),
        (say("f-a2", "Now the setting and where the app reads it:"), t0 + 9 * s),
        (
            tool(
                "f-e1",
                ToolKind::Edit,
                &format!("Edit {}", path("src/settings.rs")),
                json!({
                    "file_path": path("src/settings.rs"),
                    "edits": [
                        {
                            "old_string": "    pub font_size: f32,\n}",
                            "new_string": "    pub font_size: f32,\n    /// Save files by themselves after a pause.\n    pub autosave: bool,\n}"
                        },
                        {
                            "old_string": "        Self { theme: \"dark\".into(), font_size: 14.0 }",
                            "new_string": "        Self { theme: \"dark\".into(), font_size: 14.0, autosave: true }"
                        }
                    ]
                }),
            ),
            t0 + 11 * s,
        ),
        (end("f-e1", true, "Applied 2 edits."), t0 + 12 * s),
        (changed("src/settings.rs", FileChange::Modified), t0 + 12 * s),
        (
            tool(
                "f-e2",
                ToolKind::Edit,
                &format!("Edit {}", path("src/main.rs")),
                json!({
                    "file_path": path("src/main.rs"),
                    "old_string": "    println!(\"theme: {}\", settings.theme);",
                    "new_string": "    println!(\"theme: {}\", settings.theme);\n    if settings.autosave {\n        println!(\"autosave on\");\n    }"
                }),
            ),
            t0 + 14 * s,
        ),
        (end("f-e2", true, "The file has been updated."), t0 + 15 * s),
        (changed("src/main.rs", FileChange::Modified), t0 + 15 * s),
        (
            say(
                "f-a3",
                "Done. **todo.md** lists the launch tasks (one already ticked), and `Settings` has an `autosave` flag, on by default, which `main` reports at start.",
            ),
            t0 + 24 * s,
        ),
        (
            AgentEvent::TurnSummary {
                detail: "todo.md written; autosave setting added".into(),
                needs_action: None,
            },
            t0 + 25 * s,
        ),
        (status(ChatStatus::Done), t0 + 25 * s),
    ]
}

/// A turn that stops on a question whose text, option labels and
/// descriptions are all longer than a narrow pane is wide.
pub fn long_question(now: i64) -> Timed {
    use bhippi_protocol::{Question, QuestionOption};
    let option = |label: &str, description: &str| QuestionOption {
        label: label.into(),
        description: description.into(),
    };
    vec![
        (user("d-u2", "The Back to Anime button is broken, fix it."), now - 30_000),
        (status(ChatStatus::Running), now - 30_000),
        (
            AgentEvent::Question {
                question_id: "d-q-long".into(),
                tool_call_id: None,
                questions: vec![
                    Question {
                        id: "back".into(),
                        header: "Back button on the anime detail page".into(),
                        question: "On the anime page (like ONE PIECE), what goes wrong when you \
                                   press the \"Back to Anime\" button at the top of the page, and \
                                   does the same thing happen with the browser's own back button?"
                            .into(),
                        options: vec![
                            option(
                                "Nothing happens at all when I press it, the page just stays where it is",
                                "The button highlights on hover and can be pressed, but the page \
                                 neither moves nor reloads and the address bar keeps the same link",
                            ),
                            option(
                                "It goes to the wrong page (the home page instead of the Anime list)",
                                "A_very_long_unbroken_route_name_like_/anime/one-piece/episodes/1071/watch?source=continue-watching&ref=home",
                            ),
                            option("It works, but the list scrolls back to the top", ""),
                        ],
                        multi_select: false,
                        allow_other: true,
                    },
                    Question {
                        id: "where".into(),
                        header: "Where".into(),
                        question: "Which screens does it happen on? Pick every one you have seen \
                                   it on so the fix covers them all in one go."
                            .into(),
                        options: vec![
                            option("The desktop site in a wide window", ""),
                            option(
                                "The phone layout (narrow window or a real phone on the same Wi-Fi)",
                                "",
                            ),
                        ],
                        multi_select: true,
                        allow_other: true,
                    },
                ],
            },
            now - 20_000,
        ),
        (status(ChatStatus::Waiting), now - 20_000),
    ]
}

/// A draft far longer than any composer shows at once: long paragraphs
/// (as dictated) and many short lines.
pub fn long_draft() -> String {
    let mut text = String::from(
        "Tidy up the settings page: group the rows into cards with a header card on top, keep \
         every label on one line at narrow widths, then check the Terminal and Git pages still \
         match the others, and while you are there look at the Voice page too because its \
         sliders run past the card when the window is small.\n\n",
    );
    for n in 1..=36 {
        text.push_str(&format!("{n}. And another thing I noticed while trying the app today\n"));
    }
    text.push_str("That is everything, the last line of the draft.");
    text
}

/// What the harness did by itself (docs/harness-plan.md H1): a turn that
/// was retried and looped, one cut off by a crash, and a running turn that
/// has gone quiet.
pub fn harness_turns(now: i64) -> Timed {
    use bhippi_protocol::HarnessNotice as N;
    let t0 = now - 900_000;
    let s = 1_000;
    let notice = |notice: N| AgentEvent::Harness { notice };
    vec![
        (user("h-u1", "Fix the failing parser test."), t0),
        (status(ChatStatus::Running), t0),
        (
            notice(N::Retrying {
                attempt: 1,
                max: 3,
                delay_secs: 2,
                reason: "API Error: 529 Overloaded".into(),
            }),
            t0 + 4 * s,
        ),
        (
            notice(N::Loop { detail: "the same call: Read src/parser.rs".into(), count: 3 }),
            t0 + 30 * s,
        ),
        (say("h-a1", "The test now passes: the parser keeps trailing commas."), t0 + 60 * s),
        (status(ChatStatus::Idle), t0 + 60 * s),
        (user("h-u2", "Now run the whole test suite."), t0 + 120 * s),
        (status(ChatStatus::Running), t0 + 120 * s),
        (notice(N::CutOff { message_id: Some("h-u2".into()) }), t0 + 150 * s),
        (status(ChatStatus::Idle), t0 + 150 * s),
        (user("h-u3", "Build the release and upload it."), now - 700_000),
        (status(ChatStatus::Running), now - 700_000),
        (notice(N::Stalled { idle_secs: 600 }), now - 60_000),
    ]
}

/// Smoke `chat-widgets`: "I'm going swimming, start a timer" with a running
/// timer and three laps, then a sorted lap table and a packing checklist
/// (docs/chat-widgets-plan.md).
pub fn widget_turns(now: i64, timer_only: bool) -> Timed {
    use bhippi_protocol::widgets::{Widget, WidgetCommand as C};
    let t0 = now - 120_000;
    let at = |ms: i64| (now + ms) as u64;
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let event = |id: &str, revision: i64, widget: &Widget| AgentEvent::Widget {
        widget_id: id.into(),
        revision,
        widget: widget.clone(),
        at_ms: now as u64,
    };
    let mut timer = Widget::timer("Swim");
    timer.apply(&C::Start, at(-95_000)).ok();
    for lap in [-55_000, -10_000] {
        timer.apply(&C::Lap, at(lap)).ok();
    }
    let mut table = Widget::table(
        "Lap times",
        &s(&["Lap", "Seconds", "Note"]),
        &[s(&["1", "40", ""]), s(&["2", "45", ""]), s(&["3", "50", "Stopped for a break"])],
    )
    .expect("demo table");
    table.apply(&C::Sort { column: 1, descending: true }, 0).ok();
    let mut list =
        Widget::checklist("Pool bag", &s(&["Towel", "Goggles", "Swim cap", "Water bottle"]))
            .expect("demo checklist");
    list.apply(&C::SetDone { item: 1, done: true }, 0).ok();
    list.apply(&C::SetDone { item: 2, done: true }, 0).ok();
    let mut turns = vec![
        (user("w-u1", "I'm going swimming, start a timer."), t0),
        (status(ChatStatus::Running), t0),
        (event("timer", 4, &timer), t0 + 1_000),
        (say("w-a1", "Your swim timer is running. Tap Lap at each wall."), t0 + 2_000),
        (status(ChatStatus::Idle), t0 + 2_000),
        (
            user("w-u2", "Put my laps in a table and give me a packing list for next time."),
            t0 + 60_000,
        ),
        (status(ChatStatus::Running), t0 + 60_000),
        (event("laps", 2, &table), t0 + 61_000),
        (event("checklist", 3, &list), t0 + 62_000),
        (say("w-a2", "Click a column to sort, a cell to edit, an item to tick it."), t0 + 63_000),
        (status(ChatStatus::Idle), t0 + 63_000),
    ];
    if timer_only {
        turns.truncate(5);
    }
    turns
}

/// A reply with every kind of markdown a chat shows: headings, nested and
/// loose lists, a task list, a table, code, a quote and links. The phone's
/// demo shows the same turn, so the two can be put side by side.
pub const RICH_REPLY: &str = "## What changed

The export now keeps **every row** when a filter is on. The fix is in \
`src/export.rs:42`, and the old *page first, filter after* order is ~~kept~~ gone.

1. Read the export path
2. Found the cut happening before the filter

3. Moved `cut_page` after `filter`
   - the count now comes from the filtered rows
   - a new test covers an odd number of rows
     - with 1, 3 and 399 rows
4. Ran the export tests

### Checklist

- [x] Fix the order in `export.rs`
- [x] Add the odd-rows test
- [ ] Profile the double file read

| File | Change | Lines |
|:-----|:------:|------:|
| `src/export.rs` | reorder | +6 −4 |
| `tests/export.rs` | new test | +31 |
| `README.md` | note | +2 |

```rust
let rows = filter(rows, &query);
let page = cut_page(&rows, 399, PAGE);
assert_eq!(page.len(), expected);
```

> Reading the file once and keeping the header would save about a third of the time.

---

Details are on [the export page](https://example.com/export).";

/// A finished turn with [`RICH_REPLY`], then a running one whose task list is
/// half done while a test runs.
pub fn rich_turns(now: i64) -> Timed {
    let t0 = now - 6 * 60_000;
    let s = 1_000;
    let todo = |content: &str, doing: &str, status| PlanItem {
        content: content.into(),
        status,
        active_form: Some(doing.into()),
    };
    let items = vec![
        todo(
            "Find where rows are dropped",
            "Finding where rows are dropped",
            PlanItemStatus::Completed,
        ),
        todo(
            "Move the cut after the filter",
            "Moving the cut after the filter",
            PlanItemStatus::Completed,
        ),
        todo("Run the export tests", "Running the export tests", PlanItemStatus::InProgress),
        todo("Write the summary", "Writing the summary", PlanItemStatus::Pending),
    ];
    let todos = todos_json(&items);
    vec![
        (user("r-u1", "Why does the export drop the last row when the filter is on?"), t0),
        (status(ChatStatus::Running), t0),
        (
            tool(
                "r-g1",
                ToolKind::Search,
                "Grep cut_page",
                json!({ "pattern": "cut_page", "path": "src" }),
            ),
            t0 + 2 * s,
        ),
        (end("r-g1", true, "src/export.rs:40: let page = cut_page(&rows, n, PAGE);"), t0 + 3 * s),
        (
            tool(
                "r-r1",
                ToolKind::Read,
                "Read src/export.rs",
                json!({ "file_path": "src/export.rs" }),
            ),
            t0 + 4 * s,
        ),
        (end("r-r1", true, "fn export(rows: &[Row]) { … }"), t0 + 5 * s),
        (
            tool(
                "r-e1",
                ToolKind::Edit,
                "Edit src/export.rs",
                json!({ "file_path": "src/export.rs", "old_string": "a", "new_string": "b" }),
            ),
            t0 + 8 * s,
        ),
        (end("r-e1", true, ""), t0 + 9 * s),
        (say("r-a1", RICH_REPLY), t0 + 20 * s),
        (status(ChatStatus::Done), t0 + 20 * s),
        (user("r-u2", "Good. Now run the tests and sum it up."), now - 40 * s),
        (status(ChatStatus::Running), now - 40 * s),
        (tool("r-todo", ToolKind::Other, "Update the plan", todos), now - 38 * s),
        (AgentEvent::PlanUpdate { items }, now - 38 * s),
        (end("r-todo", true, "Todos have been modified successfully"), now - 38 * s),
        (
            tool(
                "r-b1",
                ToolKind::Bash,
                "cargo test export",
                json!({ "command": "cargo test export", "description": "Run the export tests" }),
            ),
            now - 30 * s,
        ),
    ]
}
