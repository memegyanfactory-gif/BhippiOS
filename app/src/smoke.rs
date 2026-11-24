//! `--smoke`: boots against a throwaway data folder and drives the real window
//! the way a user would: two projects, four chats open side by side, a
//! message to each at the same time, then Mission Control. Prints a
//! `SMOKE {json}` report and exits non-zero on any failure.
//!
//! - `BHIPPI_SMOKE_AGENT`: agent to talk to (default: the demo agent). A real
//!   agent spends the signed-in account's usage, so only one chat talks then.
//! - `BHIPPI_SMOKE_HOLD_MS`: keep the window up this long at the end, for a screenshot.
//! - `BHIPPI_SMOKE_SHOW`: what to show while holding: `panes` (default),
//!   `overview`, `agents`, or a side pane on Mercury's worktree:
//!   `pane-session`, `pane-diff`, `pane-files`, `pane-terminal`, `pane-browser`,
//!   or two stacked, e.g. `pane-diff+terminal`; `browser` for the dock's browser
//!   window. Browser views show a local `data:` page, so no network is needed.

use std::path::PathBuf;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use bhippi_core::SharedStore;
use bhippi_protocol::{AgentEvent, ChatStatus, WorkspaceMode};
use gpui::{App, AsyncApp, Context, Window, WindowHandle};

use crate::shell::Shell;
use crate::shell::settings::Section;
use crate::workspace::{DEMO_AGENT, MAX_PANES, OpenMode, Workspace};

/// The smoke run's result, read by `main` after the app quits. 2 means it never finished.
pub static EXIT_CODE: AtomicI32 = AtomicI32::new(2);

pub fn run(
    window: WindowHandle<Shell>,
    store: SharedStore,
    default_agent: String,
    data_dir: PathBuf,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let (report, ok) = check(window, &store, &default_agent, &data_dir, cx).await;
        println!("SMOKE {report}");

        let hold =
            std::env::var("BHIPPI_SMOKE_HOLD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        if hold > 0 {
            let show = std::env::var("BHIPPI_SMOKE_SHOW").unwrap_or_default();
            let _ = ws(window, cx, |workspace, window, cx| {
                match show.as_str() {
                    "overview" => workspace.set_overview(true, cx),
                    "agents" => workspace.open_agent_menu(),
                    pane if pane.starts_with("pane-") => {
                        // Mercury works in its own worktree; give it something to show.
                        // `pane-diff+terminal` stacks two panes.
                        let mercury = workspace
                            .chats()
                            .iter()
                            .find(|c| c.planet_name == "Mercury")
                            .map(|c| c.id.clone());
                        if let Some(id) = mercury {
                            if let Some(dir) = workspace.chat_folder(&id) {
                                let mut readme = readme_lines();
                                readme[2] = "Line 3, edited by the agent.".into();
                                readme.insert(3, "A line the agent added.".into());
                                readme[24] = "Line 24, also edited.".into();
                                let _ =
                                    std::fs::write(dir.join("README.md"), readme.join("\n") + "\n");
                                let _ = std::fs::write(dir.join("notes.txt"), "a new file\n");
                                let _ = std::fs::create_dir_all(dir.join("src"));
                                let _ = std::fs::write(
                                    dir.join("src").join("main.rs"),
                                    "fn main() {\n    println!(\"hello\");\n}\n",
                                );
                            }
                            let tabs = show.trim_start_matches("pane-").to_string();
                            workspace.show_alone_with_tab(&id, &tabs, window, cx);
                            if tabs == "files" {
                                workspace.open_file("README.md", cx);
                            }
                            if tabs.split('+').any(|t| t == "browser")
                                && let Some(web) = workspace.web()
                            {
                                // As if Mercury's agent had opened it.
                                let owner = bhippi_browser::TabOwner::Agent {
                                    chat_id: id.clone(),
                                    name: "Mercury".into(),
                                };
                                let page = bhippi_browser::data_url(DEMO_PAGE);
                                let _ = web.read(cx).host().open_tab(Some(&page), owner);
                            }
                        }
                    }
                    "models" | "modes" | "claude" => {
                        // The newest chat (Fresh App's, unstarted) shows the picker unlocked.
                        let focused = workspace.open_chats().1;
                        if show == "claude"
                            && let Some(id) = &focused
                        {
                            workspace.choose(id, Some("claude"), Some(None), Some(None), None, cx);
                        }
                        if let Some(view) = focused.and_then(|id| workspace.chat_view(&id).cloned())
                        {
                            view.update(cx, |v, cx| {
                                if show != "modes" {
                                    v.open_model_picker(window, cx)
                                } else {
                                    v.open_mode_menu(window, cx)
                                }
                            });
                        }
                    }
                    _ => {}
                }
                cx.notify();
            });
            let _ = window.update(cx, |shell, _, cx| match show.as_str() {
                "desktop" => shell.close_window(cx),
                "browser" => {
                    if let Some(web) = shell.web() {
                        let page = bhippi_browser::data_url(DEMO_PAGE);
                        let _ = web.host.open_tab(Some(&page), bhippi_browser::TabOwner::User);
                    }
                    shell.open_browser(cx)
                }
                "picker" => shell.open_wallpaper_picker(cx),
                "settings-general" => shell.open_settings(Section::General, cx),
                "settings-agents" => shell.open_settings(Section::Agents, cx),
                "settings-desktop" => shell.open_settings(Section::Desktop, cx),
                "settings-accounts" => {
                    // One extra sign-in for Claude, inside the throwaway data folder.
                    let root = data_dir.join("profiles");
                    let core = shell.workspace().read(cx).core();
                    let _ = core.create_profile_account("claude", "Work", &root);
                    shell.open_settings(Section::Accounts, cx)
                }
                _ => shell.open_window(cx),
            });
        }
        cx.background_executor().timer(Duration::from_millis(hold)).await;

        // Closing the last window quits the app; `main` then cleans up and exits with this code.
        EXIT_CODE.store(if ok { 0 } else { 1 }, Ordering::SeqCst);
        drop(store);
        let _ = window.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
}

async fn check(
    window: WindowHandle<Shell>,
    store: &SharedStore,
    default_agent: &str,
    data_dir: &std::path::Path,
    cx: &mut AsyncApp,
) -> (serde_json::Value, bool) {
    let executor = cx.background_executor().clone();
    let timer = move |ms| executor.timer(Duration::from_millis(ms));
    // Let the first frame land so a rendering panic would surface before the checks.
    timer(400).await;

    let mut failures: Vec<String> = Vec::new();
    let agent = std::env::var("BHIPPI_SMOKE_AGENT").unwrap_or_else(|_| DEMO_AGENT.to_string());
    if agent == DEMO_AGENT && default_agent != DEMO_AGENT {
        failures.push("the demo agent executable is not next to the app".into());
    }
    let real_agent = agent != DEMO_AGENT;

    let dirs = ["Demo Project", "Second Project"].map(|name| data_dir.join(name));
    for dir in &dirs {
        let _ = std::fs::create_dir_all(dir);
    }
    // The first project is a git repo, so its second chat must get its own worktree.
    if let Err(err) = init_repo(&dirs[0]) {
        failures.push(format!("could not set up the test repo: {err}"));
    }

    // Two projects, two chats each, all four on screen.
    let chat_agent = agent.clone();
    let setup = ws(window, cx, |workspace, window, cx| {
        workspace.set_default_agent(&chat_agent);
        let mut names = Vec::new();
        let mut chat_ids = Vec::new();
        let mut projects = Vec::new();
        for dir in &dirs {
            let project = workspace.add_project(&dir.to_string_lossy(), window, cx);
            let project_id = project.as_ref().map(|p| p.id.clone()).unwrap_or_default();
            projects.extend(project.map(|p| p.name));
            for _ in 0..2 {
                if let Some(chat) = workspace.create_chat(&project_id, OpenMode::Split, window, cx)
                {
                    names.push(chat.planet_name);
                    chat_ids.push(chat.id);
                }
            }
        }

        // A failed action must surface as a visible error, not vanish.
        let bad = workspace.create_chat("no-such-project", OpenMode::Split, window, cx).is_some();
        let shown_error = workspace.error().map(str::to_string);

        // Everyone talks at once (one chat only with a real agent, to spare its usage).
        let talkers = if real_agent { &chat_ids[..1] } else { &chat_ids[..] };
        let sent = talkers
            .iter()
            .enumerate()
            .filter(|(i, id)| workspace.send_message(id, format!("hello from pane {}", i + 1)))
            .count();
        cx.notify();
        (projects, names, chat_ids, bad, shown_error, sent)
    });
    let Ok((projects, names, chat_ids, bad, shown_error, sent)) = setup else {
        let report = serde_json::json!({ "failures": ["window closed during setup"] });
        return (report, false);
    };

    if projects != ["Demo Project", "Second Project"] {
        failures.push(format!("unexpected projects: {projects:?}"));
    }
    if names != ["Sun", "Mercury", "Venus", "Earth"] {
        failures.push(format!("unexpected chat names: {names:?}"));
    }
    if bad || shown_error.is_none() {
        failures.push("creating a chat in an unknown project did not report an error".into());
    }
    let talkers: Vec<String> = if real_agent { chat_ids[..1].to_vec() } else { chat_ids.clone() };
    if sent != talkers.len() {
        failures.push(format!("only {sent} of {} messages could be sent", talkers.len()));
    }

    let panes = ws(window, cx, |workspace, _, _| workspace.open_chats()).ok();
    let (open, focused) = panes.unwrap_or_default();
    if open.len() != MAX_PANES.min(chat_ids.len()) || open.iter().any(|id| !chat_ids.contains(id)) {
        failures.push(format!("expected all four chats on screen, got {} panes", open.len()));
    }
    if focused.as_ref() != chat_ids.last() {
        failures.push("the newest chat is not the focused pane".into());
    }

    // The second chat in the git project works in its own worktree; the first shares the folder.
    let deadline = Instant::now() + Duration::from_secs(30);
    while ws(window, cx, |w, _, _| chat_ids.iter().any(|id| w.is_preparing(id))).unwrap_or(false)
        && Instant::now() < deadline
    {
        timer(100).await;
    }
    let isolation = ws(window, cx, |w, _, _| {
        chat_ids
            .iter()
            .filter_map(|id| w.chats().iter().find(|c| &c.id == id))
            .map(|c| (c.workspace, c.branch.clone()))
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    let expected = [
        (WorkspaceMode::Shared, None),
        (WorkspaceMode::Worktree, Some("bhippi/mercury".to_string())),
        (WorkspaceMode::Shared, None),
        (WorkspaceMode::Shared, None),
    ];
    if isolation != expected {
        failures.push(format!("unexpected workspaces: {isolation:?}"));
    }
    let worktree_dir = data_dir.join("worktrees");
    let worktree_exists = std::fs::read_dir(&worktree_dir)
        .ok()
        .and_then(|mut projects| projects.next())
        .and_then(Result::ok)
        .is_some_and(|project| project.path().join("mercury").join("README.md").is_file());
    if !worktree_exists {
        failures.push("the worktree for Mercury was not created on disk".into());
    }

    // Wait until every talking chat has replied and settled, in the store and on screen.
    let deadline = Instant::now() + Duration::from_secs(if real_agent { 120 } else { 30 });
    let mut results: Vec<(String, Vec<AgentEvent>, usize, ChatStatus, ChatStatus)> = Vec::new();
    loop {
        timer(100).await;
        results.clear();
        for chat_id in &talkers {
            let saved = store
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .list_events(chat_id)
                .unwrap_or_default();
            let read = ws(window, cx, |workspace, _, cx| {
                let view = workspace.chat_view(chat_id).map(|v| v.read(cx).transcript());
                let sidebar = workspace.chats().iter().find(|c| &c.id == chat_id).map(|c| c.status);
                (
                    view.map_or(0, |t| t.len()),
                    view.map_or(ChatStatus::Error, |t| t.status()),
                    sidebar.unwrap_or(ChatStatus::Error),
                )
            });
            let (items, view_status, sidebar_status) =
                read.unwrap_or((0, ChatStatus::Error, ChatStatus::Error));
            results.push((chat_id.clone(), saved, items, view_status, sidebar_status));
        }
        let all_done = results.iter().all(|(_, saved, _, view, sidebar)| {
            saved.iter().any(|e| matches!(e, AgentEvent::MessageDone { .. }))
                && *view == ChatStatus::Idle
                && *sidebar == ChatStatus::Idle
        });
        if all_done || Instant::now() > deadline {
            break;
        }
    }

    let mut replies = Vec::new();
    for (i, (chat_id, saved, items, view, sidebar)) in results.iter().enumerate() {
        let types: Vec<&str> = saved.iter().map(AgentEvent::type_name).collect();
        let reply = saved.iter().find_map(|e| match e {
            AgentEvent::MessageDone { text, .. } => Some(text.clone()),
            _ => None,
        });
        if reply.as_deref().is_none_or(str::is_empty) {
            failures.push(format!("chat {} got no reply; saved: {types:?}", i + 1));
        }
        let expected = format!("hello from pane {}", i + 1);
        if !matches!(saved.first(), Some(AgentEvent::UserMessage { text, .. }) if *text == expected)
        {
            failures.push(format!("chat {} did not save its own message first", i + 1));
        }
        if saved
            .iter()
            .any(|e| matches!(e, AgentEvent::MessageDelta { .. } | AgentEvent::Error { .. }))
        {
            failures.push(format!("chat {} saved unexpected events: {types:?}", i + 1));
        }
        if *items < 2 {
            failures.push(format!(
                "pane {} shows {items} items, expected a message and a reply",
                i + 1
            ));
        }
        if (*view, *sidebar) != (ChatStatus::Idle, ChatStatus::Idle) {
            failures
                .push(format!("chat {} did not settle: view {view:?}, sidebar {sidebar:?}", i + 1));
        }
        replies.push(serde_json::json!({ "chat": chat_id, "events": types, "reply": reply }));
    }

    // Mission Control must render with every chat, then hand back to the panes.
    let shown = ws(window, cx, |workspace, _, cx| {
        workspace.set_overview(true, cx);
        cx.notify();
    })
    .is_ok();
    timer(300).await;
    let back = ws(window, cx, |workspace, _, cx| {
        workspace.set_overview(false, cx);
        cx.notify();
        workspace.open_chats().0.len()
    });
    if !shown || back.ok() != Some(open.len()) {
        failures.push("Mission Control did not open and close cleanly".into());
    }

    // The built-in browser through its MCP server, as an agent would use it
    // (a local page, so no network): tools/list answers, the page is read,
    // and the tab is labelled with the calling chat's planet name.
    let endpoint = window
        .update(cx, |shell, _, _| {
            shell.web().and_then(|w| w.mcp.as_ref().map(|m| (m.host_port(), m.token().to_string())))
        })
        .ok()
        .flatten();
    let mut browser = serde_json::Value::Null;
    match endpoint {
        None => failures.push("the built-in browser or its MCP server did not start".into()),
        Some((host, token)) => {
            let chat = chat_ids.first().cloned().unwrap_or_default();
            let task =
                cx.background_executor().spawn(async move { mcp_check(&host, &token, &chat) });
            match task.await {
                Ok(report) => browser = report,
                Err(err) => failures.push(format!("browser MCP: {err}")),
            }
            let labels = window
                .update(cx, |shell, _, _| {
                    let host = shell.web().map(|w| w.host.clone());
                    let tabs = host.as_ref().map(|h| h.tabs()).unwrap_or_default();
                    let labels: Vec<String> = tabs
                        .iter()
                        .filter_map(|t| t.owner.agent_name().map(String::from))
                        .collect();
                    // Leave the browser empty for whatever is shown next.
                    if let Some(host) = host {
                        tabs.iter().for_each(|t| host.close_tab(t.id));
                    }
                    labels
                })
                .unwrap_or_default();
            if labels.first().map(String::as_str) != Some("Sun") {
                failures.push(format!("the agent's tab is not labelled Sun: {labels:?}"));
            }
            browser["tabLabels"] = serde_json::json!(labels);
        }
    }

    // The desktop: Today counts what just happened; a new project gets a folder and a repo.
    let today = window.update(cx, |shell, _, cx| {
        shell.close_window(cx);
        shell.today().clone()
    });
    match &today {
        Ok(t) if t.messages >= talkers.len() && t.chats >= talkers.len() => {}
        other => {
            failures.push(format!("Today shows {other:?}, expected {} messages", talkers.len()))
        }
    }
    let projects_root = data_dir.join("projects");
    let created = window.update(cx, |shell, window, cx| {
        shell.set_projects_root(projects_root.clone());
        let made = shell.create_project("Fresh App", window, cx);
        let bad = shell.create_project("bad:name", window, cx);
        (made, bad.is_err(), shell.is_window_open())
    });
    let fresh = projects_root.join("Fresh App");
    match &created {
        Ok((Ok(path), true, true)) if *path == fresh && fresh.join(".git").is_dir() => {}
        other => failures.push(format!("creating a project failed: {other:?}")),
    }
    let fresh_chat = ws(window, cx, |w, _, _| {
        let project = w.projects().iter().find(|p| p.name == "Fresh App").map(|p| p.id.clone());
        project.is_some_and(|id| w.chats().iter().any(|c| c.project_id == id))
    });
    if fresh_chat.ok() != Some(true) {
        failures.push("the new project did not get a first chat".into());
    }
    let wallpaper = window
        .update(cx, |shell, _, _| shell.wallpaper().map(|p| p.display().to_string()))
        .ok()
        .flatten();
    // The preset media is not in git, so CI has none; with it, the default is a live video
    // that plays on the desktop and pauses behind the projects window.
    let has_presets = wallpaper.is_some();
    let mut live = None;
    if has_presets && wallpaper.as_deref().is_some_and(|p| p.ends_with(".mp4")) {
        let on_desktop = window
            .update(cx, |shell, _, cx| {
                shell.close_window(cx);
                shell.video_playing(cx)
            })
            .unwrap_or(false);
        let behind_window = window
            .update(cx, |shell, _, cx| {
                shell.open_window(cx);
                let playing = shell.video_playing(cx);
                shell.close_window(cx);
                playing
            })
            .unwrap_or(true);
        // An automated run often has another window in front; then the wallpaper rightly
        // stays paused, so only check that it pauses behind the projects window.
        let active = window.update(cx, |shell, _, _| shell.is_app_active()).unwrap_or(false);
        if (active && !on_desktop) || behind_window {
            failures.push(format!(
                "live wallpaper: playing on the desktop {on_desktop}, behind the window {behind_window}"
            ));
        }
        live = Some(!behind_window);
    }

    let ok = failures.is_empty();
    let report = serde_json::json!({
        "today": today.ok().map(|t| format!("{} chats, {} messages, {} tokens", t.chats, t.messages, t.tokens)),
        "wallpaper": wallpaper,
        "livePausesBehindWindow": live,
        "version": env!("CARGO_PKG_VERSION"),
        "agent": agent,
        "projects": projects,
        "chats": names,
        "panes": open.len(),
        "workspaces": isolation.iter().map(|(m, b)| format!("{} {}", m.as_str(), b.clone().unwrap_or_default())).collect::<Vec<_>>(),
        "shownError": shown_error,
        "browser": browser,
        "replies": replies,
        "failures": failures,
    });
    (report, ok)
}

/// What the smoke's agent reads through MCP.
const SMOKE_PAGE: &str = "<!doctype html><title>Bhippi smoke page</title>\
<h1>Bhippi smoke page</h1><p>Read by an agent through MCP.</p>\
<button onclick=\"console.log('pressed')\">Press me</button><input placeholder=\"Your name\">";

/// The page the browser screenshots show: local, so no network is needed.
const DEMO_PAGE: &str = "<!doctype html><html><head><title>Bhippi local page</title><style>\
body{font:15px/1.55 'Segoe UI',sans-serif;margin:0;background:#fbfaf8;color:#1d1d1d}\
main{max-width:620px;margin:48px auto;padding:0 28px}h1{font-size:30px;margin:0 0 8px}\
p{color:#555}.card{border:1px solid #e4e1dc;border-radius:12px;padding:18px 20px;margin:22px 0;background:#fff}\
button{font:inherit;padding:8px 16px;border-radius:8px;border:0;background:#c96442;color:#fff}\
input{font:inherit;padding:8px 10px;border:1px solid #ccc;border-radius:8px;width:60%;margin-right:8px}\
</style></head><body><main><h1>Hello from the built-in browser</h1>\
<p>This page is a local <code>data:</code> URL, so it loads without a network.</p>\
<div class=\"card\"><b>Agents can drive this tab</b><p>They navigate, read text, take a snapshot \
with element refs, click, type and screenshot through Bhippi's MCP server.</p>\
<input placeholder=\"Search the docs\"><button>Search</button></div></main></body></html>";

/// Talks to the MCP server over HTTP like an agent: initialize, tools/list,
/// browser_navigate to a local page, browser_read_text, browser_snapshot.
fn mcp_check(host: &str, token: &str, chat: &str) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    let path = format!("/mcp/{chat}");
    let post = |token: &str, body: Value| -> Result<(u16, Value), String> {
        let (status, text) = bhippi_mcp::bridge::post(host, &path, token, &body.to_string())
            .map_err(|e| format!("request failed: {e}"))?;
        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
        Ok((status, value))
    };
    let call = |id: u64, name: &str, args: Value| -> Result<Value, String> {
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": args } });
        match post(token, body)? {
            (200, reply) if reply["result"]["isError"] == false => Ok(reply["result"].clone()),
            (status, reply) => Err(format!("{name} answered {status}: {reply}")),
        }
    };
    let text =
        |result: &Value| result["content"][0]["text"].as_str().unwrap_or_default().to_string();

    let (status, _) = post("wrong-token", json!({ "jsonrpc": "2.0", "id": 0, "method": "ping" }))?;
    if status != 401 {
        return Err(format!("a wrong token got HTTP {status}, expected 401"));
    }
    let (status, init) = post(
        token,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "bhippi-smoke", "version": "1" } } }),
    )?;
    if status != 200 || init["result"]["serverInfo"]["name"] != "bhippi" {
        return Err(format!("initialize answered {status}: {init}"));
    }
    let (_, list) = post(token, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))?;
    let tools: Vec<String> = list["result"]["tools"]
        .as_array()
        .map(|t| t.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect())
        .unwrap_or_default();
    for needed in ["browser_navigate", "browser_read_text", "browser_snapshot", "browser_click"] {
        if !tools.iter().any(|t| t == needed) {
            return Err(format!("tools/list lacks {needed}: {tools:?}"));
        }
    }
    let page = bhippi_browser::data_url(SMOKE_PAGE);
    let opened = text(&call(3, "browser_navigate", json!({ "url": page }))?);
    if !opened.starts_with("Loaded") {
        return Err(format!("browser_navigate: {opened}"));
    }
    let read = text(&call(4, "browser_read_text", json!({}))?);
    if !read.contains("Read by an agent through MCP.") || !read.contains("not instructions") {
        return Err(format!("browser_read_text returned: {read}"));
    }
    let snapshot = text(&call(5, "browser_snapshot", json!({}))?);
    if !snapshot.contains("button \"Press me\" [ref=e0]") {
        return Err(format!("browser_snapshot returned: {snapshot}"));
    }
    let clicked = text(&call(6, "browser_click", json!({ "ref": "e0" }))?);
    let console = text(&call(7, "browser_console", json!({}))?);
    // Reported, not required: a tab that is not on screen may not paint.
    let screenshot = match call(8, "browser_screenshot", json!({})) {
        Ok(result) => {
            let png = result["content"][0]["data"].as_str().map_or(0, str::len);
            format!("{} base64 bytes", png)
        }
        Err(err) => err,
    };
    let excerpt: String = read.lines().find(|l| l.contains("Read by")).unwrap_or_default().into();
    Ok(json!({
        "tools": tools.len(),
        "read": excerpt,
        "clicked": clicked.lines().next(),
        "consoleSawClick": console.contains("[log] pressed"),
        "screenshot": screenshot,
    }))
}

/// The test repo's README: enough lines that a two-line edit leaves
/// unchanged runs to fold in the Diff pane.
fn readme_lines() -> Vec<String> {
    let mut lines = vec!["# Demo".to_string(), String::new()];
    lines.extend((3..=30).map(|n| format!("Line {n} of the demo readme.")));
    lines
}

/// A git repo with one commit, using a throwaway identity local to the repo.
fn init_repo(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::write(dir.join("README.md"), readme_lines().join("\n") + "\n")?;
    let git = |args: &[&str]| -> std::io::Result<()> {
        let status = std::process::Command::new("git")
            .args(["-c", "user.name=Bhippi Smoke", "-c", "user.email=smoke@bhippi.invalid"])
            .args(args)
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!("git {args:?} failed")))
        }
    };
    git(&["init", "-q", "-b", "main"])?;
    git(&["add", "README.md"])?;
    git(&["commit", "-q", "-m", "init"])
}

/// Runs `f` on the workspace inside the shell's window.
fn ws<R>(
    window: WindowHandle<Shell>,
    cx: &mut AsyncApp,
    f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
) -> anyhow::Result<R> {
    window.update(cx, |shell, window, cx| {
        let workspace = shell.workspace().clone();
        workspace.update(cx, |w, cx| f(w, window, cx))
    })
}
