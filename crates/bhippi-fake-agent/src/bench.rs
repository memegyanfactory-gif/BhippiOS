//! `bench` mode: a free stand-in for `claude -p --output-format stream-json`
//! in HarnessBench (harness plan H0.5), so the bench machinery runs in CI
//! without tokens.
//!
//! It reads the message from standard input, then does what the JSON file
//! named by `FAKE_BENCH_SOLUTION` says (`files` to write, `delete`, `tools`
//! to report, `reply`), reporting each step in Claude Code's stream-JSON
//! format (`system` init, `assistant` tool uses, `user` tool results, a
//! final `result` with usage and a zero cost). Without a solution it only
//! replies that it cannot do the task. A message containing
//! `FAKE_LIMIT` ends in a usage-limit error instead.

use std::io::Read;

use serde_json::{Value, json};

pub(crate) fn run(args: &[String]) {
    let mut prompt = String::new();
    let _ = std::io::stdin().read_to_string(&mut prompt);
    let model = args
        .iter()
        .position(|a| a == "--model")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| "fake-bench".into());
    emit(
        json!({"type": "system", "subtype": "init", "model": model, "tools": ["Write", "Bash", "Task"], "cwd": super::bench_cwd()}),
    );
    if prompt.contains("FAKE_LIMIT") {
        emit(
            json!({"type": "result", "subtype": "success", "is_error": true, "result": "You've hit your usage limit", "total_cost_usd": 0.0}),
        );
        return;
    }
    let solution: Value = std::env::var("FAKE_BENCH_SOLUTION")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let mut n = 0;
    let mut tool = |name: &str, input: Value, result: &str, error: bool| {
        n += 1;
        let id = format!("toolu_fake_{n}");
        emit(
            json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}}),
        );
        emit(
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": result, "is_error": error}]}}),
        );
    };
    for (path, body) in solution.get("files").and_then(Value::as_object).into_iter().flatten() {
        let body = body.as_str().unwrap_or_default();
        let target = std::path::Path::new(path);
        if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
            let _ = std::fs::create_dir_all(parent);
        }
        let ok = std::fs::write(target, body).is_ok();
        tool(
            "Write",
            json!({"file_path": path, "content": body}),
            if ok { "written" } else { "failed" },
            !ok,
        );
    }
    for path in solution.get("delete").and_then(Value::as_array).into_iter().flatten() {
        let path = path.as_str().unwrap_or_default();
        let ok = std::fs::remove_file(path).is_ok();
        tool("Bash", json!({"command": format!("rm {path}")}), "", !ok);
    }
    for name in solution.get("tools").and_then(Value::as_array).into_iter().flatten() {
        tool(name.as_str().unwrap_or("Tool"), json!({}), "done", false);
    }
    let reply = solution
        .get("reply")
        .and_then(Value::as_str)
        .filter(|r| !r.is_empty())
        .unwrap_or("I cannot do this task.");
    emit(
        json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [{"type": "text", "text": reply}]}}),
    );
    emit(json!({
        "type": "result", "subtype": "success", "is_error": false, "result": reply,
        "ttft_ms": 1, "duration_ms": 2, "total_cost_usd": 0.0,
        "usage": {"input_tokens": prompt.len() / 4, "output_tokens": reply.len() / 4, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}
    }));
}

fn emit(value: Value) {
    println!("{value}");
}
