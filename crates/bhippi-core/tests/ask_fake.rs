//! A quick question goes to the chat's own provider, whatever it is: through
//! a short session for agents without a fast route (ACP agents such as
//! Antigravity or OpenCode, and Codex). Never another provider.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bhippi_adapters::{AcpAdapter, AcpAgentConfig, CodexAdapter};
use bhippi_core::ask_agent;
use bhippi_protocol::AgentAdapter;

fn fake_agent() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let output = Command::new(cargo)
            .args(["build", "-p", "bhippi-fake-agent", "--message-format=json"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output()
            .expect("run cargo build for the fake agent");
        assert!(output.status.success(), "building bhippi-fake-agent failed");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|m| {
                m["reason"] == "compiler-artifact" && m["target"]["name"] == "bhippi-fake-agent"
            })
            .find_map(|m| m["executable"].as_str().map(PathBuf::from))
            .expect("cargo reported no bhippi-fake-agent executable")
    })
}

async fn ask(adapter: Arc<dyn AgentAdapter>) -> Result<String, String> {
    tokio::time::timeout(
        Duration::from_secs(60),
        ask_agent(&adapter, "Name a branch for: fix the hook", None, &[]),
    )
    .await
    .expect("the question timed out")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_acp_agent_answers_through_a_short_session_of_its_own() {
    let adapter: Arc<dyn AgentAdapter> = Arc::new(AcpAdapter::new(AcpAgentConfig::new(
        "fake",
        "Fake Agent",
        fake_agent().to_string_lossy(),
        [] as [&str; 0],
    )));
    let answer = ask(adapter).await.expect("an answer");
    assert!(!answer.trim().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_answers_through_a_short_session_of_its_own() {
    let adapter: Arc<dyn AgentAdapter> =
        Arc::new(CodexAdapter::with_command(fake_agent().to_string_lossy(), ["codex-app-server"]));
    let answer = ask(adapter).await.expect("an answer");
    assert!(!answer.trim().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_agent_says_so_instead_of_borrowing_another() {
    let adapter: Arc<dyn AgentAdapter> =
        Arc::new(CodexAdapter::with_command("bhippi-no-such-codex", Vec::<String>::new()));
    assert!(ask(adapter).await.is_err());
}
