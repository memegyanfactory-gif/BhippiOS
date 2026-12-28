//! The composer's `/` command menu and `@` file picker: what they list and
//! how typing filters it. Drawing is in `chat_view::composer_menu`.

use std::path::{Path, PathBuf};

use bhippi_protocol::{AgentCommand, BhippiCommand};

use crate::videos::{ASKS, Ask};

/// Where a command in the menu comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandSource {
    /// Bhippi runs it itself.
    Bhippi(BhippiCommand),
    /// Built into the agent's CLI; sent as the message text.
    Agent,
    /// One of the agent's skills (or its user/plugin commands).
    Skill,
    /// `.claude/commands/<name>.md` in the chat's folder: its text (with
    /// `$ARGUMENTS` filled in) is what gets sent.
    Project(String),
    /// Something to ask for where videos are made.
    Video(&'static Ask),
}

/// One row of the `/` menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuCommand {
    pub name: String,
    pub description: String,
    pub hint: Option<String>,
    pub aliases: Vec<String>,
    pub source: CommandSource,
}

impl MenuCommand {
    /// The argument is required (`<path>`): Enter fills the command in
    /// rather than running it bare.
    pub fn needs_argument(&self) -> bool {
        self.hint.as_deref().is_some_and(|h| h.trim_start().starts_with('<'))
    }
}

/// A project command read from `.claude/commands`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectCommand {
    pub name: String,
    pub description: String,
    pub hint: Option<String>,
    /// The prompt, without its front matter.
    pub body: String,
}

/// Every command for the menu, in order: Bhippi's own, the agent's, its
/// skills, the project's. An agent command Bhippi also offers (`/clear`,
/// `/model`, …) is left out: Bhippi's handles it (and passes `/compact` on
/// to agents that compact natively). A project command the agent already
/// lists (Claude reads `.claude/commands` itself) is left out too.
pub fn catalog(
    bhippi: &[BhippiCommand],
    agent: &[AgentCommand],
    project: &[ProjectCommand],
) -> Vec<MenuCommand> {
    let mut out: Vec<MenuCommand> = bhippi
        .iter()
        .map(|c| MenuCommand {
            name: c.name().to_owned(),
            description: c.description().to_owned(),
            hint: c.hint().map(str::to_owned),
            aliases: c.aliases().iter().map(|a| (*a).to_owned()).collect(),
            source: CommandSource::Bhippi(*c),
        })
        .collect();
    let taken = |out: &[MenuCommand], name: &str| {
        out.iter().any(|c| c.name.eq_ignore_ascii_case(name) || c.aliases.iter().any(|a| a == name))
    };
    let (skills, builtin): (Vec<&AgentCommand>, Vec<&AgentCommand>) =
        agent.iter().filter(|c| bhippi_protocol::is_listed(c)).partition(|c| c.skill);
    for command in builtin.into_iter().chain(skills) {
        if taken(&out, &command.name) || BhippiCommand::parse(&command.name).is_some() {
            continue;
        }
        out.push(MenuCommand {
            name: command.name.clone(),
            description: command.description.clone(),
            hint: command.argument_hint.clone(),
            aliases: command.aliases.clone(),
            source: if command.skill { CommandSource::Skill } else { CommandSource::Agent },
        });
    }
    for command in project {
        if taken(&out, &command.name) {
            continue;
        }
        out.push(MenuCommand {
            name: command.name.clone(),
            description: command.description.clone(),
            hint: command.hint.clone(),
            aliases: Vec::new(),
            source: CommandSource::Project(command.body.clone()),
        });
    }
    out
}

/// The same with what can be asked for where videos are made, on top. A name
/// that is taken stays with who has it.
pub fn with_videos(commands: Vec<MenuCommand>) -> Vec<MenuCommand> {
    let free = |ask: &&Ask| !commands.iter().any(|c| c.name.eq_ignore_ascii_case(ask.name));
    let asks = ASKS.iter().filter(free).map(|ask| MenuCommand {
        name: ask.name.to_owned(),
        description: ask.about.to_owned(),
        hint: ask.hint.map(str::to_owned),
        aliases: ask.also.iter().map(|a| (*a).to_owned()).collect(),
        source: CommandSource::Video(ask),
    });
    let mut all: Vec<MenuCommand> = asks.collect();
    all.extend(commands);
    all
}

/// The commands matching `query` (what follows the `/`), best first:
/// name prefix, alias prefix, a word of the name, letters in order, then
/// the description. An empty query keeps the catalog's order.
pub fn filter<'a>(commands: &'a [MenuCommand], query: &str) -> Vec<&'a MenuCommand> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return commands.iter().collect();
    }
    let mut scored: Vec<(u32, usize, &MenuCommand)> = commands
        .iter()
        .enumerate()
        .filter_map(|(ix, c)| command_score(c, &query).map(|s| (s, ix, c)))
        .collect();
    scored.sort_by_key(|(score, ix, _)| (std::cmp::Reverse(*score), *ix));
    scored.into_iter().map(|(_, _, c)| c).collect()
}

fn command_score(command: &MenuCommand, query: &str) -> Option<u32> {
    let name = command.name.to_ascii_lowercase();
    if name == query {
        return Some(100);
    }
    if name.starts_with(query) {
        return Some(90);
    }
    if command.aliases.iter().any(|a| a.to_ascii_lowercase().starts_with(query)) {
        return Some(80);
    }
    if name.split([':', '-', '_']).any(|word| word.starts_with(query)) {
        return Some(70);
    }
    if subsequence(&name, query) {
        return Some(50);
    }
    let description = command.description.to_ascii_lowercase();
    (query.len() >= 3 && description.contains(query)).then_some(20)
}

/// The query's characters appear in `text` in order.
fn subsequence(text: &str, query: &str) -> bool {
    let mut chars = text.chars();
    query.chars().all(|q| chars.by_ref().any(|c| c == q))
}

/// What the `/` menu filters by: the text is one `/word` and the caret is
/// in it (or right after it).
pub fn slash_query(text: &str, caret: usize) -> Option<&str> {
    let rest = text.strip_prefix('/')?;
    let caret = caret.min(text.len());
    if caret == 0 {
        return None;
    }
    let word_end = 1 + rest.find(char::is_whitespace).unwrap_or(rest.len());
    (caret <= word_end).then(|| &text[1..caret])
}

/// The `@` being typed at the caret: where it starts and what follows it
/// so far. The `@` must start the text or follow whitespace.
pub fn mention_query(text: &str, caret: usize) -> Option<(usize, &str)> {
    let caret = caret.min(text.len());
    let before = text.get(..caret)?;
    let at = before.rfind('@')?;
    let query = &before[at + 1..];
    if query.contains(char::is_whitespace) || query.starts_with('"') {
        return None;
    }
    let starts_word = at == 0 || before[..at].ends_with(char::is_whitespace);
    starts_word.then_some((at, query))
}

/// A file or folder of the chat's working folder, for the `@` picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Relative, with `/` between parts; folders end with `/`.
    pub path: String,
    pub dir: bool,
}

impl FileEntry {
    /// The last part ("main.rs", "src/").
    pub fn name(&self) -> &str {
        let trimmed = self.path.trim_end_matches('/');
        let start = trimmed.rfind('/').map_or(0, |i| i + 1);
        &self.path[start..]
    }

    /// The folder it is in ("crates/app/src/"), empty at the top.
    pub fn parent(&self) -> &str {
        let trimmed = self.path.trim_end_matches('/');
        trimmed.rfind('/').map_or("", |i| &self.path[..=i])
    }
}

/// Most entries a scan keeps (big folders stay responsive).
pub const MAX_ENTRIES: usize = 30_000;

/// The files and folders under `root`, respecting `.gitignore` (and
/// skipping hidden ones, `node_modules`, `target`, `.git`), folders first
/// within each level, at most [`MAX_ENTRIES`].
pub fn scan_files(root: &Path) -> Vec<FileEntry> {
    let walker = ignore::WalkBuilder::new(root)
        .hidden(true)
        .git_ignore(true)
        .git_exclude(true)
        .require_git(false)
        .sort_by_file_path(|a, b| a.cmp(b))
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(name.as_ref(), "node_modules" | "target" | ".git")
        })
        .build();
    let mut out = Vec::new();
    for entry in walker.flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else { continue };
        let dir = entry.file_type().is_some_and(|t| t.is_dir());
        let mut path = rel.to_string_lossy().replace('\\', "/");
        if dir {
            path.push('/');
        }
        out.push(FileEntry { path, dir });
        if out.len() >= MAX_ENTRIES {
            break;
        }
    }
    out
}

/// The entries matching `query`, best first, at most `limit`. Recently
/// mentioned paths (`recent`, newest first) lead; with no query the picker
/// shows them and then the top level.
pub fn rank_files<'a>(
    entries: &'a [FileEntry],
    query: &str,
    recent: &[String],
    limit: usize,
) -> Vec<&'a FileEntry> {
    let query = query.trim().replace('\\', "/").to_ascii_lowercase();
    let recent_rank = |e: &FileEntry| recent.iter().position(|r| *r == e.path);
    if query.is_empty() {
        let mut out: Vec<&FileEntry> =
            recent.iter().filter_map(|r| entries.iter().find(|e| e.path == *r)).collect();
        for entry in entries.iter().filter(|e| !e.path.trim_end_matches('/').contains('/')) {
            if out.len() >= limit {
                break;
            }
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
        out.truncate(limit);
        return out;
    }
    let mut scored: Vec<(i32, usize, &FileEntry)> = entries
        .iter()
        .enumerate()
        .filter_map(|(ix, e)| {
            let mut score = file_score(e, &query)?;
            if let Some(rank) = recent_rank(e) {
                score += 40 - (rank.min(20) as i32);
            }
            Some((score, ix, e))
        })
        .collect();
    scored.sort_by_key(|(score, ix, _)| (std::cmp::Reverse(*score), *ix));
    scored.into_iter().take(limit).map(|(_, _, e)| e).collect()
}

fn file_score(entry: &FileEntry, query: &str) -> Option<i32> {
    let path = entry.path.to_ascii_lowercase();
    let name = entry.name().trim_end_matches('/').to_ascii_lowercase();
    // Shorter paths win ties: "src/" before "src/app/src/".
    let short = -(path.len().min(200) as i32) / 8;
    if name == query.trim_end_matches('/') {
        return Some(120 + short);
    }
    if name.starts_with(query) {
        return Some(100 + short);
    }
    if path.starts_with(query) {
        return Some(95 + short);
    }
    if name.contains(query) {
        return Some(80 + short);
    }
    if path.contains(query) {
        return Some(60 + short);
    }
    if subsequence(&name, query) {
        return Some(40 + short);
    }
    subsequence(&path, query).then_some(20 + short)
}

/// The project's commands: `.claude/commands/*.md` (a sub-folder adds a
/// `folder:` prefix, as in Claude Code).
pub fn scan_project_commands(root: &Path) -> Vec<ProjectCommand> {
    let dir = root.join(".claude").join("commands");
    let mut out = Vec::new();
    collect_commands(&dir, "", &mut out, 0);
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn collect_commands(dir: &Path, prefix: &str, out: &mut Vec<ProjectCommand>, depth: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() && depth < 3 {
            collect_commands(&path, &format!("{prefix}{name}:"), out, depth + 1);
        } else if let Some(stem) = name.strip_suffix(".md")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push(parse_project_command(&format!("{prefix}{stem}"), &text));
        }
    }
}

/// A command file: optional `---` front matter (`description`,
/// `argument-hint`), then the prompt. Without a description, the first
/// non-empty line of the prompt is used.
pub fn parse_project_command(name: &str, text: &str) -> ProjectCommand {
    let text = text.replace("\r\n", "\n");
    let (front, body) = match text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---")) {
        Some((front, body)) => (front.to_owned(), body.trim_start_matches('-').to_owned()),
        None => (String::new(), text.clone()),
    };
    let field = |key: &str| {
        front.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            (k.trim() == key).then(|| v.trim().trim_matches(['"', '\'']).to_owned())
        })
    };
    let body = body.trim().to_owned();
    let description = field("description").filter(|d| !d.is_empty()).unwrap_or_else(|| {
        body.lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or_default()
            .trim_start_matches('#')
            .trim()
            .to_owned()
    });
    ProjectCommand {
        name: name.to_owned(),
        description,
        hint: field("argument-hint").filter(|h| !h.is_empty()),
        body,
    }
}

/// A project command's prompt with its arguments filled in: `$ARGUMENTS`
/// (all of them), `$1`… (by position). With no placeholder, the arguments
/// follow as `ARGUMENTS: …`, like Claude Code does.
pub fn expand_project_command(body: &str, args: &str) -> String {
    let args = args.trim();
    let words: Vec<&str> = args.split_whitespace().collect();
    let mut used = false;
    let mut out = String::with_capacity(body.len() + args.len());
    let mut rest = body;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if let Some(tail) = after.strip_prefix("ARGUMENTS") {
            out.push_str(args);
            used = true;
            rest = tail;
        } else if let Some(digits) =
            after.get(..after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len()))
            && !digits.is_empty()
        {
            let n: usize = digits.parse().unwrap_or(0);
            out.push_str(n.checked_sub(1).and_then(|i| words.get(i)).copied().unwrap_or_default());
            used = true;
            rest = &after[digits.len()..];
        } else {
            out.push('$');
            rest = after;
        }
    }
    out.push_str(rest);
    if !used && !args.is_empty() {
        out.push_str("\n\nARGUMENTS: ");
        out.push_str(args);
    }
    out
}

/// The existing paths `@` mentions in `text` name under `folder` (folders
/// included), absolute, in order.
pub fn mentioned_files(text: &str, folder: &Path) -> Vec<PathBuf> {
    bhippi_protocol::mention_paths(text)
        .into_iter()
        .filter_map(|m| {
            let rel = m.trim_end_matches(['/', '\\']);
            if rel.is_empty() {
                return None;
            }
            let path = folder.join(rel);
            path.exists().then_some(path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(name: &str, skill: bool) -> AgentCommand {
        AgentCommand { skill, ..AgentCommand::new(name, format!("{name} it")) }
    }

    #[test]
    fn the_catalog_puts_bhippi_first_and_drops_duplicates() {
        let bhippi = [BhippiCommand::Clear, BhippiCommand::Compact, BhippiCommand::Usage];
        let agent = [
            agent("compact", false),
            agent("cost", false),
            agent("context", false),
            agent("docx", true),
            agent("init", false),
        ];
        let project = [
            parse_project_command("deploy", "Ship it to $1"),
            parse_project_command("init", "shadowed by the agent's"),
        ];
        let names: Vec<String> =
            catalog(&bhippi, &agent, &project).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["clear", "compact", "usage", "context", "init", "docx", "deploy"]);
    }

    #[test]
    fn filtering_prefers_name_prefixes() {
        let commands = catalog(
            &[BhippiCommand::Clear, BhippiCommand::Compact, BhippiCommand::Usage],
            &[
                agent("context", false),
                agent("code-review", false),
                agent("security-review", false),
            ],
            &[],
        );
        let names =
            |q: &str| filter(&commands, q).into_iter().map(|c| c.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("c")[..3], ["clear", "compact", "context"]);
        assert_eq!(names("cost"), ["usage"]);
        assert_eq!(names("review")[..2], ["code-review", "security-review"]);
        assert_eq!(names("").len(), commands.len());
        assert!(names("zzz").is_empty());
    }

    #[test]
    fn the_slash_menu_opens_only_on_the_first_word() {
        assert_eq!(slash_query("/", 1), Some(""));
        assert_eq!(slash_query("/com", 4), Some("com"));
        assert_eq!(slash_query("/com", 2), Some("c"));
        assert_eq!(slash_query("/compact keep", 13), None);
        assert_eq!(slash_query("/compact keep", 8), Some("compact"));
        assert_eq!(slash_query("hi /x", 5), None);
        assert_eq!(slash_query("/x", 0), None);
    }

    #[test]
    fn the_mention_picker_follows_the_at() {
        assert_eq!(mention_query("@", 1), Some((0, "")));
        assert_eq!(mention_query("see @src/ma", 11), Some((4, "src/ma")));
        assert_eq!(mention_query("mail a@b", 8), None);
        assert_eq!(mention_query("@src/main.rs now", 16), None);
        assert_eq!(mention_query("@a b @c", 3), None);
    }

    #[test]
    fn files_rank_by_name_then_path() {
        let e = |p: &str| FileEntry { path: p.into(), dir: p.ends_with('/') };
        let entries = vec![
            e("README.md"),
            e("src/"),
            e("src/main.rs"),
            e("src/app/"),
            e("src/app/main_view.rs"),
            e("docs/main.md"),
        ];
        let paths = |q: &str, recent: &[String]| {
            rank_files(&entries, q, recent, 10)
                .into_iter()
                .map(|e| e.path.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(paths("main", &[])[0], "src/main.rs");
        assert_eq!(paths("src", &[])[0], "src/");
        assert_eq!(paths("smr", &[])[0], "src/main.rs");
        // Recent mentions lead, then the top level.
        assert_eq!(paths("", &["docs/main.md".into()]), ["docs/main.md", "README.md", "src/"]);
        assert_eq!(e("src/app/main_view.rs").name(), "main_view.rs");
        assert_eq!(e("src/app/").name(), "app/");
        assert_eq!(e("src/app/").parent(), "src/");
        assert_eq!(e("README.md").parent(), "");
    }

    #[test]
    fn project_commands_read_their_front_matter() {
        let text = "---\r\ndescription: Deploy the app\r\nargument-hint: <env>\r\n---\r\nDeploy to $ARGUMENTS now.\r\n";
        let command = parse_project_command("ops:deploy", text);
        assert_eq!(command.description, "Deploy the app");
        assert_eq!(command.hint.as_deref(), Some("<env>"));
        assert_eq!(command.body, "Deploy to $ARGUMENTS now.");
        let plain = parse_project_command("review", "# Review the diff\n\nCheck it.");
        assert_eq!(plain.description, "Review the diff");
        assert_eq!(plain.hint, None);
    }

    #[test]
    fn arguments_fill_the_placeholders() {
        assert_eq!(
            expand_project_command("Deploy to $ARGUMENTS.", "staging"),
            "Deploy to staging."
        );
        assert_eq!(expand_project_command("Move $1 to $2 ($3)", "a b"), "Move a to b ()");
        assert_eq!(expand_project_command("Fix it", "fast"), "Fix it\n\nARGUMENTS: fast");
        assert_eq!(expand_project_command("Costs $ 5", ""), "Costs $ 5");
    }

    #[test]
    fn scans_respect_gitignore_and_find_commands() {
        let root = std::env::temp_dir().join(format!("bhippi-slash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("build")).unwrap();
        std::fs::create_dir_all(root.join(".claude/commands/ops")).unwrap();
        std::fs::write(root.join(".gitignore"), "build/\n").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("build/out.bin"), "x").unwrap();
        std::fs::write(root.join(".claude/commands/review.md"), "Review $ARGUMENTS").unwrap();
        std::fs::write(root.join(".claude/commands/ops/deploy.md"), "Deploy").unwrap();
        let paths: Vec<String> = scan_files(&root).into_iter().map(|e| e.path).collect();
        assert!(paths.contains(&"src/".to_string()) && paths.contains(&"src/main.rs".to_string()));
        assert!(!paths.iter().any(|p| p.starts_with("build")), "{paths:?}");
        let names: Vec<String> = scan_project_commands(&root).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["ops:deploy", "review"]);
        let found = mentioned_files("look at @src/main.rs and @src/ and @nope.rs", &root);
        assert_eq!(found, vec![root.join("src/main.rs"), root.join("src")]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
