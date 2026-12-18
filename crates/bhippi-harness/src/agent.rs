//! How each agent is started headless for one trial.
//!
//! - `claude`: the native `claude.exe` that npm's `claude.cmd` runs (so
//!   guidance with line breaks and quotes reaches it intact), in print mode
//!   with stream-JSON output, the candidate's model, `--append-system-prompt`
//!   (as the app sends it), `--allowedTools`, `--max-budget-usd`, and
//!   `--strict-mcp-config` so only the task's MCP servers load.
//! - `codex`: `node …/@openai/codex/bin/codex.js exec --json` (what
//!   `codex.cmd` runs), the workspace-write sandbox, no approvals, an
//!   ephemeral session, the guidance as `developer_instructions` (the app
//!   sends it as the thread's `developerInstructions`).
//! - `fake`: `bhippi-fake-agent bench`, which writes Claude's format and
//!   does what the task's `fake` solution says; free.
//!
//! The message always goes in on standard input.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::candidate::Candidate;

/// Which output format the agent writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Claude,
    Codex,
}

/// An agent the bench can start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSpec {
    Claude { program: PathBuf },
    Codex { node: PathBuf, script: PathBuf },
    Fake { program: PathBuf },
}

impl AgentSpec {
    pub fn id(&self) -> &'static str {
        match self {
            Self::Claude { .. } => "claude",
            Self::Codex { .. } => "codex",
            Self::Fake { .. } => "fake",
        }
    }

    pub fn format(&self) -> Format {
        match self {
            Self::Codex { .. } => Format::Codex,
            _ => Format::Claude,
        }
    }

    /// Finds an installed agent: `BHIPPI_BENCH_CLAUDE` / `BHIPPI_BENCH_CODEX`
    /// first, else npm's global folder on `PATH`. `fake` needs the program.
    pub fn locate(id: &str, fake_program: Option<&Path>) -> Result<Self, String> {
        match id {
            "fake" => fake_program.map(|p| Self::Fake { program: p.to_owned() }).ok_or_else(|| {
                "the fake agent was not found (cargo build -p bhippi-fake-agent)".into()
            }),
            "claude" => {
                if let Some(p) = std::env::var_os("BHIPPI_BENCH_CLAUDE") {
                    return Ok(Self::Claude { program: p.into() });
                }
                let dir = npm_dir("claude").ok_or("claude is not on PATH")?;
                let native = dir.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe");
                let program = if native.is_file() { native } else { dir.join("claude") };
                Ok(Self::Claude { program })
            }
            "codex" => {
                if let Some(p) = std::env::var_os("BHIPPI_BENCH_CODEX") {
                    return Ok(Self::Codex { node: "node".into(), script: p.into() });
                }
                let dir = npm_dir("codex").ok_or("codex is not on PATH")?;
                let script = dir.join("node_modules/@openai/codex/bin/codex.js");
                if !script.is_file() {
                    return Err(format!("{} is missing", script.display()));
                }
                Ok(Self::Codex { node: "node".into(), script })
            }
            other => Err(format!("unknown agent {other} (use claude, codex or fake)")),
        }
    }

    /// The command for one trial. `system` is the standing guidance; `mcp`
    /// the MCP servers as `(name, program, args)`; `writable` are folders
    /// outside `workdir` the agent's commands must be able to write (the
    /// shared cargo target; Codex's sandbox refuses them otherwise).
    pub fn command(
        &self,
        candidate: &Candidate,
        system: &str,
        mcp: &[(String, PathBuf, Vec<String>)],
        workdir: &Path,
        writable: &[PathBuf],
    ) -> Command {
        let agent = candidate.agent(self.id());
        let model = candidate.model(self.id());
        let mut cmd = match self {
            Self::Claude { program } | Self::Fake { program } => {
                let mut cmd = Command::new(program);
                if matches!(self, Self::Fake { .. }) {
                    cmd.arg("bench");
                }
                cmd.args(["-p", "--output-format", "stream-json", "--verbose"]);
                if let Some(model) = &model {
                    cmd.args(["--model", model]);
                }
                if let Some(effort) = &agent.effort {
                    cmd.args(["--effort", effort]);
                }
                if !system.is_empty() {
                    cmd.args(["--append-system-prompt", system]);
                }
                cmd.args(["--permission-mode", "acceptEdits", "--allowedTools"]);
                cmd.args(&candidate.tools.claude_allowed);
                let mut servers = serde_json::Map::new();
                for (name, program, args) in mcp {
                    servers.insert(
                        name.clone(),
                        serde_json::json!({ "command": program, "args": args }),
                    );
                    cmd.arg(format!("mcp__{name}"));
                }
                cmd.args(["--strict-mcp-config", "--mcp-config"]);
                cmd.arg(serde_json::json!({ "mcpServers": servers }).to_string());
                cmd.args([
                    "--max-budget-usd",
                    &format!("{:.2}", candidate.limits.budget_usd_per_trial),
                ]);
                cmd
            }
            Self::Codex { node, script } => {
                let mut cmd = Command::new(node);
                cmd.arg(script);
                cmd.args([
                    "exec",
                    "--json",
                    "--sandbox",
                    "workspace-write",
                    "--skip-git-repo-check",
                    "--ephemeral",
                    "-c",
                    "approval_policy=\"never\"",
                ]);
                if let Some(model) = &model {
                    cmd.args(["-m", model]);
                }
                if let Some(effort) = &agent.effort {
                    cmd.args(["-c", &format!("model_reasoning_effort={}", toml_string(effort))]);
                }
                if !system.is_empty() {
                    cmd.args(["-c", &format!("developer_instructions={}", toml_string(system))]);
                }
                for (name, program, args) in mcp {
                    cmd.args([
                        "-c",
                        &format!(
                            "mcp_servers.{name}.command={}",
                            toml_string(&program.to_string_lossy())
                        ),
                    ]);
                    let list: Vec<String> = args.iter().map(|a| toml_string(a)).collect();
                    cmd.args(["-c", &format!("mcp_servers.{name}.args=[{}]", list.join(","))]);
                    cmd.args([
                        "-c",
                        &format!("mcp_servers.{name}.default_tools_approval_mode=\"approve\""),
                    ]);
                }
                for dir in writable {
                    cmd.arg("--add-dir").arg(dir);
                }
                cmd.args(["-C"]).arg(workdir).arg("-");
                cmd
            }
        };
        cmd.current_dir(workdir);
        cmd
    }
}

/// A TOML basic string (JSON's escaping is a subset TOML accepts).
fn toml_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// The folder on `PATH` holding npm's `<name>.cmd` (or `<name>`).
fn npm_dir(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find(|dir| {
        dir.join(format!("{name}.cmd")).is_file()
            || dir
                .join("node_modules")
                .join(match name {
                    "claude" => "@anthropic-ai",
                    _ => "@openai",
                })
                .is_dir()
                && dir.join(name).is_file()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_gets_guidance_tools_budget_and_only_our_mcp() {
        let spec = AgentSpec::Claude { program: "claude.exe".into() };
        let cmd =
            spec.command(&Candidate::baseline(), "Be brief.\n\nReally.", &[], Path::new("."), &[]);
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let at = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].clone());
        assert_eq!(at("--append-system-prompt").as_deref(), Some("Be brief.\n\nReally."));
        assert_eq!(at("--model").as_deref(), Some("sonnet"));
        assert_eq!(at("--max-budget-usd").as_deref(), Some("2.00"));
        assert!(args.contains(&"--strict-mcp-config".to_owned()));
    }

    #[test]
    fn codex_gets_developer_instructions_as_toml() {
        let spec = AgentSpec::Codex { node: "node".into(), script: "codex.js".into() };
        let cmd = spec.command(
            &Candidate::baseline(),
            "say \"hi\"\nthen stop",
            &[("bhippi-game".into(), "bhippi.exe".into(), vec!["--game-mcp".into()])],
            Path::new("w"),
            &["t".into()],
        );
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.contains(&r#"developer_instructions="say \"hi\"\nthen stop""#.to_owned()));
        assert!(args.contains(&r#"mcp_servers.bhippi-game.args=["--game-mcp"]"#.to_owned()));
        assert_eq!(args.last().map(String::as_str), Some("-"));
        assert!(args.windows(2).any(|w| w[0] == "--add-dir" && w[1] == "t"));
    }
}
