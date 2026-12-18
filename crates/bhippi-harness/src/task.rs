//! Bench tasks: what the agent is asked, the scratch folder it starts in, and
//! the deterministic criteria a finished trial is checked against.
//!
//! A task set is one JSON file (`{"tasks": [...]}`). Files are inline, big
//! inputs (long logs, long sources) are generated from a seed, so the set
//! stays small and every trial starts from the same bytes.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Which set a task belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskSet {
    /// The set candidates are tuned and compared on.
    Dev,
    /// Only for final checks; the optimiser never reads it or its results.
    HeldOut,
}

impl TaskSet {
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Dev => "dev.json",
            Self::HeldOut => "heldout.json",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// `rust`, `landing`, `multi-file`, `subagent`, `long-context`, `intent`,
    /// `game`, `slow` …; `--only`/`--skip` filter on them.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The one message the agent gets.
    pub prompt: String,
    /// Files written into the scratch folder before the agent starts.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// Files generated from a seed (long inputs).
    #[serde(default)]
    pub generate: Vec<Generate>,
    /// Extra MCP servers the agent gets (`bhippi-game`).
    #[serde(default)]
    pub mcp: Vec<String>,
    /// Hard time limit for one trial.
    #[serde(default = "default_minutes")]
    pub minutes: u32,
    pub criteria: Vec<Criterion>,
    /// What the fake agent does for this task (free CI runs, H0.5). Without
    /// it the fake agent only replies, and the task fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fake: Option<FakeSolution>,
}

fn default_minutes() -> u32 {
    15
}

/// The fake agent's scripted answer: files it writes and deletes, tools it
/// reports, and its reply.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FakeSolution {
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub delete: Vec<String>,
    /// Extra tool calls to report (name only), e.g. `Task` for a sub-agent.
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub reply: String,
}

/// A generated file: `count` lines from `template` (`{i}` is the line number
/// from 1, `{r}` a hex number from the seed), with `inserts` placed at
/// given line numbers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generate {
    pub path: String,
    pub count: u32,
    pub seed: u64,
    pub template: String,
    #[serde(default)]
    pub inserts: Vec<Insert>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Insert {
    /// 1-based line number the text replaces.
    pub at: u32,
    pub text: String,
}

impl Generate {
    pub fn render(&self) -> String {
        let mut state = self.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut out = String::new();
        for i in 1..=self.count {
            // xorshift64*: the same numbers on every PC.
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let r = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
            let line = match self.inserts.iter().find(|ins| ins.at == i) {
                Some(ins) => ins.text.clone(),
                None => self
                    .template
                    .replace("{i}", &i.to_string())
                    .replace("{r}", &format!("{:08x}", r >> 32)),
            };
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}

/// One deterministic check of a finished trial. Paths are relative to the
/// scratch folder, with `/`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Criterion {
    FileExists {
        path: String,
    },
    FileAbsent {
        path: String,
    },
    /// The file contains `text` (case-insensitive when `ignore_case`).
    FileContains {
        path: String,
        text: String,
        #[serde(default)]
        ignore_case: bool,
    },
    /// The file does not contain `text` (a missing file passes).
    FileLacks {
        path: String,
        text: String,
    },
    /// The file is byte-for-byte what the task started with.
    Unchanged {
        path: String,
    },
    /// No file outside `allow` changed, appeared or went away.
    NoEditsExcept {
        #[serde(default)]
        allow: Vec<String>,
    },
    LineCount {
        path: String,
        min: usize,
        max: usize,
    },
    /// The file's non-empty lines, trimmed, are exactly `lines` in order.
    LinesEqual {
        path: String,
        lines: Vec<String>,
    },
    /// The JSON value at `pointer` (RFC 6901) equals `value`.
    JsonEquals {
        path: String,
        pointer: String,
        value: Value,
    },
    /// A program run in the folder exits with `exit` (and prints `stdout`).
    /// `hidden` files (hidden tests) are written just before the run and
    /// removed after it, so the agent never sees them.
    Command {
        run: Vec<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        hidden: BTreeMap<String, String>,
        #[serde(default)]
        exit: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stdout: Option<String>,
        #[serde(default = "default_command_secs")]
        timeout_secs: u64,
    },
    /// The final reply mentions one of `any` (case-insensitive).
    ReplyContains {
        any: Vec<String>,
    },
    /// A tool whose name contains one of `any` (case-insensitive) was used.
    ToolUsed {
        any: Vec<String>,
    },
    /// Checked by code outside this crate (`gamebench` in xtask).
    External {
        name: String,
        #[serde(default)]
        arg: Value,
    },
}

fn default_command_secs() -> u64 {
    600
}

impl Criterion {
    /// A short name for reports and traces.
    pub fn label(&self) -> String {
        match self {
            Self::FileExists { path } => format!("exists {path}"),
            Self::FileAbsent { path } => format!("absent {path}"),
            Self::FileContains { path, text, .. } => format!("{path} has {text:?}"),
            Self::FileLacks { path, text } => format!("{path} lacks {text:?}"),
            Self::Unchanged { path } => format!("unchanged {path}"),
            Self::NoEditsExcept { allow } => {
                format!("no other edits (allowed: {})", allow.join(", "))
            }
            Self::LineCount { path, min, max } => format!("{path} has {min}..={max} lines"),
            Self::LinesEqual { path, lines } => format!("{path} is exactly {} lines", lines.len()),
            Self::JsonEquals { path, pointer, value } => format!("{path}{pointer} = {value}"),
            Self::Command { run, exit, hidden, .. } if hidden.is_empty() => {
                format!("`{}` exits {exit}", run.join(" "))
            }
            Self::Command { run, exit, hidden, .. } => {
                let names: Vec<&str> = hidden.keys().map(String::as_str).collect();
                format!("`{}` exits {exit} with hidden {}", run.join(" "), names.join(", "))
            }
            Self::ReplyContains { any } => format!("reply mentions {}", any.join(" | ")),
            Self::ToolUsed { any } => format!("used tool {}", any.join(" | ")),
            Self::External { name, arg } => format!("{name} {arg}"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SetFile {
    tasks: Vec<Task>,
}

/// Reads a task set file and checks it: unique ids, at least one criterion
/// each.
pub fn load_set(path: &Path) -> Result<Vec<Task>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse_set(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse_set(text: &str) -> Result<Vec<Task>, String> {
    let set: SetFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut seen = std::collections::HashSet::new();
    for task in &set.tasks {
        if !seen.insert(task.id.clone()) {
            return Err(format!("task id {} is used twice", task.id));
        }
        if task.criteria.is_empty() {
            return Err(format!("task {} has no criteria", task.id));
        }
        let hidden = task.criteria.iter().flat_map(|c| match c {
            Criterion::Command { hidden, .. } => hidden.keys().collect(),
            _ => Vec::new(),
        });
        for path in task.files.keys().chain(task.generate.iter().map(|g| &g.path)).chain(hidden) {
            if path.contains("..") || Path::new(path).is_absolute() {
                return Err(format!("task {}: file {path} leaves the scratch folder", task.id));
            }
        }
    }
    Ok(set.tasks)
}

/// Picks tasks by id or tag: `only` keeps those matching any entry (empty:
/// all), `skip` drops those matching any entry.
pub fn select<'a>(tasks: &'a [Task], only: &[String], skip: &[String]) -> Vec<&'a Task> {
    let matches = |t: &Task, list: &[String]| {
        list.iter().any(|w| *w == t.id || t.tags.iter().any(|tag| tag == w))
    };
    tasks
        .iter()
        .filter(|t| only.is_empty() || matches(t, only))
        .filter(|t| !matches(t, skip))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_files_are_the_same_every_time() {
        let g = Generate {
            path: "a.log".into(),
            count: 5,
            seed: 7,
            template: "{i} {r}".into(),
            inserts: vec![Insert { at: 3, text: "NEEDLE".into() }],
        };
        let a = g.render();
        assert_eq!(a, g.render());
        let lines: Vec<_> = a.lines().collect();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[2], "NEEDLE");
        assert!(lines[0].starts_with("1 "));
    }

    #[test]
    fn sets_refuse_duplicate_ids_and_escaping_paths() {
        let one =
            r#"{"id":"a","title":"A","prompt":"p","criteria":[{"kind":"file_exists","path":"x"}]}"#;
        assert!(parse_set(&format!(r#"{{"tasks":[{one},{one}]}}"#)).is_err());
        let bad = r#"{"tasks":[{"id":"b","title":"B","prompt":"p","files":{"../x":""},"criteria":[{"kind":"file_exists","path":"x"}]}]}"#;
        assert!(parse_set(bad).is_err());
        let unknown = r#"{"tasks":[{"id":"b","title":"B","prompt":"p","oops":1,"criteria":[]}]}"#;
        assert!(parse_set(unknown).is_err());
    }
}
