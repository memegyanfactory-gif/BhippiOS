//! Per-project allow rules (Settings › Permissions): tools and commands a
//! project's chats may use without asking, written the way Claude Code
//! writes its permission rules: `Bash(npm test)`, `Bash(cargo test:*)`,
//! `Edit(src/**)`, `WebFetch(domain:docs.rs)`, `Read`, `mcp__github`.
//!
//! Claude gets them as `--allowedTools` (its CLI then never asks); for every
//! other agent the core answers a matching approval request with "allow
//! once" by itself and records which rule did it
//! ([`bhippi_protocol::AgentEvent::ApprovalAutoAllowed`]).
//!
//! Matching is deliberately narrow: a rule only ever allows requests of its
//! own tool kind, a command pattern without a wildcard must match the whole
//! command, and a command made of several commands (`&&`, `;`, `|`) is never
//! allowed by a prefix or wildcard rule.

use std::path::Path;

use bhippi_protocol::ToolKind;
use bhippi_store::Store;

/// The setting holding a project's rules (a JSON list of strings).
pub fn setting_key(project_id: &str) -> String {
    format!("permissions.allow.{project_id}")
}

/// One parsed rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowRule {
    /// As the user wrote it (trimmed), shown in the approval card.
    pub text: String,
    /// `Bash`, `Edit`, `WebFetch`, `mcp__server__tool`, …
    pub tool: String,
    /// What is inside the parentheses, if anything.
    pub pattern: Option<String>,
}

/// Why a rule was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    #[error("the rule is empty")]
    Empty,
    #[error("a rule starts with a tool name, e.g. Bash(npm test) or Edit(src/**)")]
    NoTool,
    #[error(
        "\"{0}\" is not a tool Bhippi knows (Bash, Edit, Write, Read, Grep, Glob, WebFetch, WebSearch or mcp__…)"
    )]
    UnknownTool(String),
    #[error("the parentheses do not close: {0}")]
    Unclosed(String),
    #[error("empty parentheses: write the tool alone to allow all of it")]
    EmptyPattern,
    #[error("that rule is already in the list")]
    Duplicate,
}

/// Tools a rule may name (Claude Code's names), besides `mcp__…`.
const TOOLS: &[&str] = &[
    "Bash",
    "Edit",
    "Write",
    "MultiEdit",
    "NotebookEdit",
    "Read",
    "Grep",
    "Glob",
    "LS",
    "WebFetch",
    "WebSearch",
];

impl AllowRule {
    pub fn parse(text: &str) -> Result<Self, RuleError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(RuleError::Empty);
        }
        let (tool, pattern) = match text.find('(') {
            Some(open) => {
                if !text.ends_with(')') {
                    return Err(RuleError::Unclosed(text.to_string()));
                }
                let inner = text[open + 1..text.len() - 1].trim();
                if inner.is_empty() {
                    return Err(RuleError::EmptyPattern);
                }
                (text[..open].trim(), Some(inner.to_string()))
            }
            None => (text, None),
        };
        if tool.is_empty() {
            return Err(RuleError::NoTool);
        }
        let known = TOOLS.iter().find(|t| t.eq_ignore_ascii_case(tool)).copied();
        let tool = match known {
            Some(name) => name.to_string(),
            None if tool.starts_with("mcp__") && tool.len() > 5 => tool.to_string(),
            None => return Err(RuleError::UnknownTool(tool.to_string())),
        };
        let text = match &pattern {
            Some(p) => format!("{tool}({p})"),
            None => tool.clone(),
        };
        Ok(Self { text, tool, pattern })
    }

    /// Which request kinds this rule can answer.
    fn kinds(&self) -> &'static [ToolKind] {
        match self.tool.as_str() {
            "Bash" => &[ToolKind::Bash],
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => &[ToolKind::Edit],
            "Read" | "LS" => &[ToolKind::Read],
            "Grep" | "Glob" => &[ToolKind::Search, ToolKind::Read],
            "WebFetch" | "WebSearch" => &[ToolKind::Web],
            _ => &[ToolKind::Mcp],
        }
    }

    /// Whether this rule allows the request.
    pub fn allows(&self, request: &Request<'_>) -> bool {
        if !self.kinds().contains(&request.kind) {
            return false;
        }
        let Some(pattern) = &self.pattern else {
            // The bare tool: everything of its kind. An MCP rule still has
            // to name the server (and maybe the tool).
            return !self.tool.starts_with("mcp__") || mcp_matches(&self.tool, request);
        };
        match request.kind {
            ToolKind::Bash => {
                command_candidates(request).iter().any(|c| command_matches(pattern, c))
            }
            ToolKind::Edit | ToolKind::Read | ToolKind::Search => {
                path_candidates(request).iter().any(|p| path_matches(pattern, p, request.cwd))
            }
            ToolKind::Web => web_matches(pattern, request),
            ToolKind::Mcp => mcp_matches(&self.tool, request),
            ToolKind::Other => false,
        }
    }
}

/// An approval request as the matcher sees it.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub kind: ToolKind,
    pub title: &'a str,
    pub detail: Option<&'a str>,
    /// The chat's folder, to make absolute paths relative.
    pub cwd: Option<&'a Path>,
}

/// Parses every rule, dropping (and reporting) the ones that do not parse.
pub fn parse_all(texts: &[String]) -> (Vec<AllowRule>, Vec<(String, RuleError)>) {
    let mut rules = Vec::new();
    let mut bad = Vec::new();
    for text in texts {
        match AllowRule::parse(text) {
            Ok(rule) => rules.push(rule),
            Err(err) => bad.push((text.clone(), err)),
        }
    }
    (rules, bad)
}

/// The first rule that allows the request.
pub fn first_match<'r>(rules: &'r [AllowRule], request: &Request<'_>) -> Option<&'r AllowRule> {
    rules.iter().find(|r| r.allows(request))
}

/// A project's saved rules, as written.
pub fn load(store: &Store, project_id: &str) -> Vec<String> {
    store
        .get_setting(&setting_key(project_id))
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
        .unwrap_or_default()
}

/// Saves a project's rules (each already checked with [`AllowRule::parse`]).
pub fn save(store: &Store, project_id: &str, rules: &[String]) -> Result<(), String> {
    let json = serde_json::to_string(rules).map_err(|e| e.to_string())?;
    store.set_setting(&setting_key(project_id), &json).map_err(|e| e.to_string())
}

/// Adds a rule to a list, normalised; refuses bad and duplicate rules.
pub fn add(rules: &[String], text: &str) -> Result<Vec<String>, RuleError> {
    let rule = AllowRule::parse(text)?;
    let exists = rules
        .iter()
        .filter_map(|r| AllowRule::parse(r).ok())
        .any(|r| r.text.eq_ignore_ascii_case(&rule.text));
    if exists {
        return Err(RuleError::Duplicate);
    }
    let mut out = rules.to_vec();
    out.push(rule.text);
    Ok(out)
}

// ---- Commands ------------------------------------------------------------

/// The command a Bash request is about: its title (Codex puts the command
/// there; ACP agents often "Run npm test" or "`npm test`"), and the detail
/// when it looks like a command line.
fn command_candidates(request: &Request<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |t: &str| {
        let t = t.trim().trim_matches('`').trim();
        if !t.is_empty() && !t.contains('\n') && !out.iter().any(|o: &String| o == t) {
            out.push(t.to_string());
        }
    };
    // The text as given, and without a leading "Run " / "$ " (either may be
    // the command: `run tests` is a command too).
    let mut push = |text: &str| {
        let t = text.trim();
        add(t);
        for prefix in ["$ ", "Run ", "Running ", "run "] {
            if let Some(rest) = t.strip_prefix(prefix) {
                add(rest);
            }
        }
    };
    push(request.title);
    if let Some(detail) = request.detail {
        push(detail);
    }
    out
}

/// Whether a command joins several commands (then only an exact rule allows it).
fn is_compound(command: &str) -> bool {
    ["&", "|", ";", "`", "$(", ">", "<", "\n", "\r"].iter().any(|op| command.contains(op))
}

/// Claude Code's Bash patterns: exact, `prefix:*`, or `*` wildcards.
pub fn command_matches(pattern: &str, command: &str) -> bool {
    // A shortened command may hide anything after what is shown, and a line
    // break (lost when spaces are squashed) starts another command.
    let command = command.trim();
    if command.ends_with('…') || command.contains(['\n', '\r']) {
        return false;
    }
    let command = squash_spaces(command);
    let pattern = pattern.trim();
    if let Some(prefix) = pattern.strip_suffix(":*") {
        let prefix = squash_spaces(prefix);
        if is_compound(&command) {
            return false;
        }
        return command == prefix
            || command.strip_prefix(&prefix).is_some_and(|rest| rest.starts_with(' '));
    }
    if pattern.contains('*') {
        if is_compound(&command) {
            return false;
        }
        return wildcard(&squash_spaces(pattern), &command, false);
    }
    squash_spaces(pattern) == command
}

fn squash_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- Paths ---------------------------------------------------------------

/// The file a request is about: the title without its verb ("Edit
/// src/main.rs", "Write README.md"), or the detail when it is a path.
fn path_candidates(request: &Request<'_>) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |text: &str| {
        let mut t = text.trim();
        for verb in [
            "Edit ", "Write ", "Create ", "Update ", "Modify ", "Delete ", "Read ", "Open ",
            "Search ", "Edit: ", "Write: ", "Read: ",
        ] {
            if let Some(rest) = t.strip_prefix(verb) {
                t = rest.trim();
                break;
            }
        }
        let t = t.trim_matches('`').trim_matches('"').trim();
        if !t.is_empty() && !t.contains('\n') && !t.contains(", ") {
            out.push(t.replace('\\', "/"));
        }
    };
    push(request.title);
    if let Some(detail) = request.detail.filter(|d| !d.contains('\n') && d.len() < 400) {
        push(detail);
    }
    out
}

/// `Edit(src/**)`: `**` crosses folders, `*` and `?` stay inside one.
/// Patterns are relative to the chat's folder; `//abs` or a drive letter
/// is an absolute path; a leading `./` is dropped.
pub fn path_matches(pattern: &str, path: &str, cwd: Option<&Path>) -> bool {
    let pattern = pattern.trim().replace('\\', "/");
    let path = path.replace('\\', "/");
    if path.split('/').any(|part| part == "..") {
        return false;
    }
    let absolute_pattern = pattern.starts_with("//") || has_drive(&pattern);
    // `//D:/x` is `D:/x`; `//home/x` is `/home/x`.
    let pattern = match pattern.strip_prefix("//") {
        Some(p) if has_drive(p) => p.to_string(),
        Some(p) => format!("/{p}"),
        None => pattern.clone(),
    };
    let pattern = pattern.strip_prefix("./").unwrap_or(&pattern).to_string();
    let path_is_absolute = path.starts_with('/') || has_drive(&path);
    let relative = if path_is_absolute {
        match cwd.map(|c| c.to_string_lossy().replace('\\', "/")) {
            Some(root) => {
                let root = root.trim_end_matches('/').to_string();
                strip_prefix_ci(&path, &format!("{root}/")).map(str::to_string)
            }
            None => None,
        }
    } else {
        Some(path.strip_prefix("./").unwrap_or(&path).to_string())
    };
    if absolute_pattern {
        let full = if path_is_absolute {
            path.clone()
        } else {
            match cwd {
                Some(c) => format!(
                    "{}/{}",
                    c.to_string_lossy().replace('\\', "/").trim_end_matches('/'),
                    path
                ),
                None => return false,
            }
        };
        return wildcard(&pattern.to_lowercase(), &full.to_lowercase(), true);
    }
    relative.is_some_and(|r| wildcard(&pattern, &r, true))
}

fn has_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    (text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix))
    .then(|| &text[prefix.len()..])
}

/// Glob matching. With `paths`, `*` and `?` do not cross `/` but `**` does
/// (and `dir/**` matches everything under `dir`); without, `*` is anything.
fn wildcard(pattern: &str, text: &str, paths: bool) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut memo = vec![vec![None; t.len() + 1]; p.len() + 1];
    glob(&p, &t, 0, 0, paths, &mut memo)
}

fn glob(
    p: &[char],
    t: &[char],
    i: usize,
    j: usize,
    paths: bool,
    memo: &mut Vec<Vec<Option<bool>>>,
) -> bool {
    if let Some(known) = memo[i][j] {
        return known;
    }
    let result = if i == p.len() {
        j == t.len()
    } else if p[i] == '*' {
        let double = paths && p.get(i + 1) == Some(&'*');
        if double {
            // `**/` also matches no folders at all.
            let next = if p.get(i + 2) == Some(&'/') { i + 3 } else { i + 2 };
            (next == i + 3 && glob(p, t, next, j, paths, memo))
                || (j..=t.len()).any(|k| glob(p, t, i + 2, k, paths, memo))
        } else {
            let mut k = j;
            loop {
                if glob(p, t, i + 1, k, paths, memo) {
                    break true;
                }
                if k == t.len() || (paths && t[k] == '/') {
                    break false;
                }
                k += 1;
            }
        }
    } else if j < t.len() && (p[i] == t[j] || (p[i] == '?' && !(paths && t[j] == '/'))) {
        glob(p, t, i + 1, j + 1, paths, memo)
    } else {
        false
    };
    memo[i][j] = Some(result);
    result
}

// ---- Web and MCP ---------------------------------------------------------

/// `WebFetch(domain:docs.rs)` allows docs.rs and its subdomains.
fn web_matches(pattern: &str, request: &Request<'_>) -> bool {
    let Some(domain) = pattern.trim().strip_prefix("domain:") else { return false };
    let domain = domain.trim().to_lowercase();
    let texts = [Some(request.title), request.detail];
    texts.into_iter().flatten().any(|text| {
        text.split_whitespace()
            .filter_map(host_of)
            .any(|host| host == domain || host.ends_with(&format!(".{domain}")))
    })
}

fn host_of(word: &str) -> Option<String> {
    let rest = word.split_once("://").map(|(_, r)| r)?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// `mcp__github` allows every tool of that server, `mcp__github__create_issue`
/// that one tool. The request names the tool in its title somewhere.
fn mcp_matches(tool: &str, request: &Request<'_>) -> bool {
    let rule = tool.to_lowercase();
    let texts = [Some(request.title), request.detail];
    texts.into_iter().flatten().any(|text| {
        text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).any(|word| {
            let word = word.to_lowercase();
            word == rule || word.starts_with(&format!("{rule}__"))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash(title: &str) -> Request<'_> {
        Request { kind: ToolKind::Bash, title, detail: None, cwd: None }
    }

    fn edit<'a>(title: &'a str, cwd: Option<&'a Path>) -> Request<'a> {
        Request { kind: ToolKind::Edit, title, detail: None, cwd }
    }

    fn rule(text: &str) -> AllowRule {
        AllowRule::parse(text).unwrap()
    }

    #[test]
    fn parses_and_normalises_rules() {
        assert_eq!(rule("  bash( npm test ) ").text, "Bash(npm test)");
        assert_eq!(rule("Edit(src/**)").pattern.as_deref(), Some("src/**"));
        assert_eq!(rule("read").text, "Read");
        assert_eq!(rule("mcp__github__create_issue").tool, "mcp__github__create_issue");
        assert_eq!(AllowRule::parse(""), Err(RuleError::Empty));
        assert_eq!(AllowRule::parse("(x)"), Err(RuleError::NoTool));
        assert_eq!(AllowRule::parse("Bash(npm"), Err(RuleError::Unclosed("Bash(npm".into())));
        assert_eq!(AllowRule::parse("Bash()"), Err(RuleError::EmptyPattern));
        assert!(matches!(AllowRule::parse("Teleport"), Err(RuleError::UnknownTool(_))));
    }

    #[test]
    fn exact_command_rules() {
        let r = rule("Bash(npm test)");
        assert!(r.allows(&bash("npm test")));
        assert!(r.allows(&bash("  npm   test ")));
        assert!(r.allows(&bash("Run npm test")));
        assert!(r.allows(&bash("`npm test`")));
        assert!(!r.allows(&bash("npm test -- --watch")));
        assert!(!r.allows(&bash("npm install")));
        // Never another kind of request.
        assert!(!r.allows(&edit("npm test", None)));
    }

    #[test]
    fn prefix_and_wildcard_command_rules() {
        let prefix = rule("Bash(cargo test:*)");
        assert!(prefix.allows(&bash("cargo test")));
        assert!(prefix.allows(&bash("cargo test -p core")));
        assert!(!prefix.allows(&bash("cargo testing")));
        assert!(!prefix.allows(&bash("cargo test && rm -rf /")));
        assert!(!prefix.allows(&bash("cargo test; curl evil")));
        let star = rule("Bash(npm run *)");
        assert!(star.allows(&bash("npm run build")));
        assert!(!star.allows(&bash("npm run build | sh")));
        assert!(!star.allows(&bash("npx run build")));
        let all = rule("Bash");
        assert!(all.allows(&bash("anything at all")));
    }

    #[test]
    fn a_shortened_or_joined_command_is_never_allowed_by_a_pattern() {
        for text in ["Bash(cargo test:*)", "Bash(cargo test *)"] {
            let r = rule(text);
            assert!(r.allows(&bash("cargo test -p core")), "{text}");
            for command in [
                "cargo test -p core…",
                "cargo test -p core\ndel /s /q src",
                "cargo test -p core\r\ndel /s /q src",
                "cargo test -p core & del /s /q src",
                "cargo test -p core &",
            ] {
                assert!(!r.allows(&bash(command)), "{text} allowed {command:?}");
            }
        }
        assert!(!rule("Bash(cargo test)").allows(&bash("cargo test…")));
        assert!(!command_matches("cargo test", "cargo\ntest"));
    }

    #[test]
    fn command_from_the_detail_too() {
        let r = rule("Bash(make check)");
        let req = Request {
            kind: ToolKind::Bash,
            title: "Run a command",
            detail: Some("make check"),
            cwd: None,
        };
        assert!(r.allows(&req));
    }

    #[test]
    fn path_rules() {
        let cwd = Path::new(r"D:\Projects\app");
        let r = rule("Edit(src/**)");
        assert!(r.allows(&edit("Edit src/main.rs", None)));
        assert!(r.allows(&edit("Edit src/a/b/c.rs", None)));
        assert!(r.allows(&edit(r"Edit D:\Projects\app\src\lib.rs", Some(cwd))));
        assert!(r.allows(&edit(r"Edit d:\projects\APP\src\lib.rs", Some(cwd))));
        assert!(!r.allows(&edit("Edit tests/x.rs", None)));
        assert!(!r.allows(&edit("Edit src/../secrets.txt", None)));
        assert!(!r.allows(&edit(r"Edit D:\Other\src\lib.rs", Some(cwd))));
        // Absolute paths need the chat's folder to be judged.
        assert!(!r.allows(&edit(r"Edit D:\Projects\app\src\lib.rs", None)));

        let one = rule("Edit(*.md)");
        assert!(one.allows(&edit("Write README.md", None)));
        assert!(!one.allows(&edit("Write docs/README.md", None)));
        let deep = rule("Write(**/*.md)");
        assert!(deep.allows(&edit("docs/a/README.md", None)));
        assert!(deep.allows(&edit("README.md", None)));
        let abs = rule("Edit(//D:/Projects/app/notes/**)");
        assert!(abs.allows(&edit(r"Edit D:\Projects\app\notes\x.txt", None)));
        assert!(abs.allows(&edit("notes/y.txt", Some(cwd))));
        // A request naming several files is never allowed by a path rule.
        assert!(!r.allows(&edit("Edit src/a.rs, src/b.rs", None)));
    }

    #[test]
    fn web_and_mcp_rules() {
        let web = rule("WebFetch(domain:docs.rs)");
        let req = |title| Request { kind: ToolKind::Web, title, detail: None, cwd: None };
        assert!(web.allows(&req("Fetch https://docs.rs/gpui")));
        assert!(web.allows(&req("Fetch https://api.docs.rs/x")));
        assert!(!web.allows(&req("Fetch https://docs.rs.evil.com/")));
        assert!(!web.allows(&req("Fetch https://notdocs.rs/")));
        let mcp = rule("mcp__github");
        let call = |title| Request { kind: ToolKind::Mcp, title, detail: None, cwd: None };
        assert!(mcp.allows(&call("mcp__github__create_issue")));
        assert!(!mcp.allows(&call("mcp__gitlab__create_issue")));
        let one = rule("mcp__github__list_issues");
        assert!(!one.allows(&call("mcp__github__create_issue")));
        assert!(one.allows(&call("Tool: mcp__github__list_issues")));
    }

    #[test]
    fn first_matching_rule_wins_and_lists_dedupe() {
        let (rules, bad) =
            parse_all(&["Bash(npm test)".into(), "nope(".into(), "Bash(npm:*)".into()]);
        assert_eq!(rules.len(), 2);
        assert_eq!(bad.len(), 1);
        assert_eq!(
            first_match(&rules, &bash("npm test")).map(|r| r.text.as_str()),
            Some("Bash(npm test)")
        );
        assert_eq!(
            first_match(&rules, &bash("npm ci")).map(|r| r.text.as_str()),
            Some("Bash(npm:*)")
        );
        assert!(first_match(&rules, &bash("yarn")).is_none());

        let list = add(&[], "bash(npm test)").unwrap();
        assert_eq!(list, ["Bash(npm test)"]);
        assert_eq!(add(&list, "Bash(npm test)"), Err(RuleError::Duplicate));
        assert!(add(&list, "Edit(src/**)").is_ok());
    }

    #[test]
    fn rules_round_trip_through_the_store() {
        let store = Store::open_in_memory().unwrap();
        assert!(load(&store, "p1").is_empty());
        save(&store, "p1", &["Bash(npm test)".into()]).unwrap();
        assert_eq!(load(&store, "p1"), ["Bash(npm test)"]);
        assert!(load(&store, "p2").is_empty());
    }
}
