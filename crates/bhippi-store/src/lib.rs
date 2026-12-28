//! SQLite persistence. One [`Store`] owns the connection; the core runtime is
//! its only writer.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub use bhippi_protocol::LimitsSnapshot;
pub use bhippi_protocol::WorkspaceMode;
use bhippi_protocol::widgets::Widget;
pub use bhippi_protocol::{Account, AccountIdentity, AccountKind, SwitchStrategy};
use bhippi_protocol::{
    AgentEvent, Chat, ChatStatus, ExhaustedReason, PermissionMode, Project, next_planet_name,
};
pub use bhippi_protocol::{ChatOrigin, Handoff, HandoffStatus};
use rusqlite::{Connection, OptionalExtension, Row, params};

mod memory;
pub use memory::{Memory, MemoryKind, MemorySource};
mod turns;
pub use turns::{
    LoggedEvent, TurnMetrics, TurnOutcome, TurnTotals, totals_by_agent, turns_from_events,
};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("could not encode event: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("unknown project: {0}")]
    UnknownProject(String),
    #[error("unknown chat: {0}")]
    UnknownChat(String),
    #[error("path is not valid Unicode: {}", .0.display())]
    NonUnicodePath(PathBuf),
    #[error("unknown account: {0}")]
    UnknownAccount(String),
    #[error("agent {0} already has a default account")]
    DuplicateDefault(String),
}

/// Where a chat's agent works, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatWorkspace {
    pub mode: WorkspaceMode,
    /// The worktree's top folder; `None` for shared chats.
    pub worktree_path: Option<PathBuf>,
    pub branch: Option<String>,
    /// The worktree is the user's own (one Bhippi did not create, attached
    /// with "Work in …"): Bhippi never deletes it.
    pub external: bool,
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Settings keys of plan-limits readings: `usage-limits:<account key>`.
const LIMITS_PREFIX: &str = "usage-limits:";

/// Each entry runs once, in order. `PRAGMA user_version` records how many have run.
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE projects (
        id          TEXT PRIMARY KEY,
        name        TEXT NOT NULL,
        path        TEXT NOT NULL UNIQUE,
        created_at  INTEGER NOT NULL
    );
    CREATE TABLE chats (
        id                 TEXT PRIMARY KEY,
        project_id         TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        planet_name        TEXT NOT NULL,
        title              TEXT,
        agent_id           TEXT NOT NULL,
        model              TEXT,
        mode               TEXT NOT NULL DEFAULT 'ask',
        workspace_mode     TEXT NOT NULL DEFAULT 'shared',
        worktree_path      TEXT,
        branch             TEXT,
        native_session_id  TEXT,
        account_id         TEXT,
        status             TEXT NOT NULL DEFAULT 'idle',
        parent_chat_id     TEXT REFERENCES chats(id) ON DELETE SET NULL,
        pinned             INTEGER NOT NULL DEFAULT 0,
        archived           INTEGER NOT NULL DEFAULT 0,
        created_at         INTEGER NOT NULL,
        updated_at         INTEGER NOT NULL
    );
    CREATE INDEX chats_by_project ON chats(project_id, archived);
    CREATE TABLE events (
        chat_id  TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
        seq      INTEGER NOT NULL,
        type     TEXT NOT NULL,
        payload  TEXT NOT NULL,
        ts       INTEGER NOT NULL,
        PRIMARY KEY (chat_id, seq)
    ) WITHOUT ROWID;
    CREATE TABLE settings (
        key    TEXT PRIMARY KEY,
        value  TEXT NOT NULL
    ) WITHOUT ROWID;
",
    // 2: reasoning effort per chat.
    "ALTER TABLE chats ADD COLUMN effort TEXT;",
    // 3: several accounts per agent. `chats.account_id` (from 1) names the
    // account the chat last ran on, whose profile holds its native session.
    // API keys live in the OS credential store, never here.
    "
    CREATE TABLE accounts (
        id                TEXT PRIMARY KEY,
        agent_id          TEXT NOT NULL,
        label             TEXT NOT NULL,
        kind              TEXT NOT NULL CHECK (kind IN ('default', 'profile', 'api_key')),
        profile_dir       TEXT,
        priority          INTEGER NOT NULL,
        enabled           INTEGER NOT NULL DEFAULT 1,
        exhausted_until   INTEGER,
        exhausted_reason  TEXT,
        needs_login       INTEGER NOT NULL DEFAULT 0,
        last_used_at      INTEGER,
        created_at        INTEGER NOT NULL
    );
    CREATE INDEX accounts_by_agent ON accounts(agent_id, priority);
    CREATE UNIQUE INDEX accounts_one_default ON accounts(agent_id) WHERE kind = 'default';
",
    // 4: handoffs between chats, where a chat came from, and hidden projects
    // (the Orchestrator's own folder, which is not a user project).
    "
    CREATE TABLE handoffs (
        id            TEXT PRIMARY KEY,
        from_chat_id  TEXT REFERENCES chats(id) ON DELETE SET NULL,
        to_chat_id    TEXT REFERENCES chats(id) ON DELETE SET NULL,
        brief_md      TEXT NOT NULL,
        files_json    TEXT NOT NULL DEFAULT '[]',
        status        TEXT NOT NULL DEFAULT 'sent',
        created_at    INTEGER NOT NULL
    );
    CREATE INDEX handoffs_from ON handoffs(from_chat_id);
    CREATE INDEX handoffs_to ON handoffs(to_chat_id);
    ALTER TABLE chats ADD COLUMN origin TEXT NOT NULL DEFAULT 'user';
    ALTER TABLE projects ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;
",
    // 5: the desktop's Today counts read events by type and time.
    "CREATE INDEX events_by_type_ts ON events(type, ts);",
    // 6: sub-chats (chats under a chat, `parent_chat_id` from 1) and where
    // their latest result stands for the parent's agent; project avatars
    // ("builtin:<n>" or "file:<path>").
    "
    ALTER TABLE chats ADD COLUMN result_state TEXT;
    CREATE INDEX chats_by_parent ON chats(parent_chat_id);
    ALTER TABLE projects ADD COLUMN avatar TEXT;
",
    // 7: who each account is signed in as (its CLI's report), so the list can
    // show it and tell two sign-ins of the same email apart.
    "
    ALTER TABLE accounts ADD COLUMN email TEXT;
    ALTER TABLE accounts ADD COLUMN org_id TEXT;
    ALTER TABLE accounts ADD COLUMN org_name TEXT;
    ALTER TABLE accounts ADD COLUMN plan TEXT;
",
    // 8: the brain: what Bhippi remembers about the user (see `memory`).
    "
    CREATE TABLE memories (
        id TEXT PRIMARY KEY,
        kind TEXT NOT NULL,
        text TEXT NOT NULL,
        source TEXT NOT NULL,
        project_id TEXT,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    );
    CREATE INDEX memories_by_kind ON memories (kind, updated_at);
",
    // 9: a chat working in the user's own worktree (not made by Bhippi, never deleted by it).
    "ALTER TABLE chats ADD COLUMN worktree_external INTEGER NOT NULL DEFAULT 0;",
    // 10: distinguish a manual selection from the last automatic route.
    // Old events have no reliable account identity.
    "ALTER TABLE chats ADD COLUMN account_pinned INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE events ADD COLUMN source_agent TEXT;
     ALTER TABLE events ADD COLUMN source_model TEXT;
     ALTER TABLE events ADD COLUMN source_account TEXT;",
    // 11: per-turn metrics (harness plan H0.1), derived from the event log.
    "
    CREATE TABLE turn_metrics (
        chat_id          TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
        start_seq        INTEGER NOT NULL,
        end_seq          INTEGER NOT NULL,
        started_at       INTEGER NOT NULL,
        ended_at         INTEGER NOT NULL,
        agent_id         TEXT NOT NULL,
        model            TEXT,
        outcome          TEXT NOT NULL,
        failure          TEXT,
        wall_ms          INTEGER NOT NULL,
        first_output_ms  INTEGER,
        tool_calls       INTEGER NOT NULL,
        tool_errors      INTEGER NOT NULL,
        retries          INTEGER NOT NULL,
        input_tokens     INTEGER NOT NULL,
        output_tokens    INTEGER NOT NULL,
        cache_tokens     INTEGER NOT NULL,
        cost_usd         REAL,
        PRIMARY KEY (chat_id, start_seq)
    ) WITHOUT ROWID;
    CREATE INDEX turn_metrics_by_time ON turn_metrics(ended_at);
",
    // Live chat widgets (docs/chat-widgets-plan.md): one versioned record
    // per chat and widget id, a `bhippi_protocol::widgets::Widget` as JSON.
    "CREATE TABLE chat_widgets (
        chat_id TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
        widget_id TEXT NOT NULL,
        kind TEXT NOT NULL,
        revision INTEGER NOT NULL,
        state_json TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (chat_id, widget_id)
    ) WITHOUT ROWID;",
];

/// Where a sub-chat's latest finished turn stands for its parent's agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultState {
    /// Finished, and the parent's agent has not seen it yet.
    Pending,
    /// The parent's agent read it (`subchat_result`, `subchat_wait`).
    Collected,
    /// Sent to the parent's agent as a message.
    Delivered,
}

impl ResultState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Collected => "collected",
            Self::Delivered => "delivered",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "collected" => Some(Self::Collected),
            "delivered" => Some(Self::Delivered),
            _ => None,
        }
    }
}

/// A chat's place in the chat tree, archived chats included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatLink {
    pub id: String,
    pub project_id: String,
    pub parent_chat_id: Option<String>,
    pub origin: ChatOrigin,
    pub archived: bool,
}

/// What [`Store::add_handoff`] needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewHandoff {
    pub from_chat_id: String,
    pub to_chat_id: String,
    pub brief_md: String,
    pub files: Vec<String>,
}

const HANDOFF_COLUMNS: &str =
    "id, from_chat_id, to_chat_id, brief_md, files_json, status, created_at";

const ACCOUNT_COLUMNS: &str = "id, agent_id, label, kind, profile_dir, priority, enabled, exhausted_until, exhausted_reason, needs_login, last_used_at, created_at, email, org_id, org_name, plan";

/// Settings keys for account switching.
const AUTO_SWITCH_KEY: &str = "accounts.auto_switch";
const STRATEGY_KEY: &str = "accounts.strategy";

/// What [`Store::add_account`] needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAccount {
    /// `None` makes a fresh id. Profiles pass the id their folder is named after.
    pub id: Option<String>,
    pub agent_id: String,
    pub label: String,
    pub kind: AccountKind,
    pub profile_dir: Option<PathBuf>,
    pub needs_login: bool,
}

const CHAT_COLUMNS: &str = "id, project_id, planet_name, title, agent_id, status, pinned, archived, created_at, updated_at, workspace_mode, branch, model, effort, mode, parent_chat_id, origin";
/// `projects.hidden`: the user took the project off the list; its chats and
/// their history stay, and adding the folder again brings them back. (0: shown,
/// 1: the Orchestrator's hidden folder.)
const PUT_AWAY: i64 = 2;

/// Chats of projects the user sees (not the Orchestrator's hidden folder).
const VISIBLE_PROJECT: &str = "project_id IN (SELECT id FROM projects WHERE hidden = 0)";

pub struct Store {
    conn: Connection,
    /// Where each running tool's newest report is stored, so the next one
    /// can replace it (see [`Store::append_from`]).
    reports: HashMap<ReportKey, i64>,
}

/// A tool's reports: the chat, the task it runs in (if any) and its call.
type ReportKey = (String, Option<String>, String);

/// The task and tool call `event` is about, and whether it is that tool's
/// last word. `None`: not a tool's report or end.
fn tool_report(event: &AgentEvent) -> Option<(Option<&str>, &str, bool)> {
    match event {
        AgentEvent::ToolUpdate { tool_call_id, .. } => Some((None, tool_call_id, false)),
        AgentEvent::ToolEnd { tool_call_id, .. } => Some((None, tool_call_id, true)),
        AgentEvent::TaskEvent { task_id, event, .. } => {
            let (_, call, ended) = tool_report(event)?;
            Some((Some(task_id), call, ended))
        }
        _ => None,
    }
}

impl Store {
    /// The live widgets of `chat` (docs/chat-widgets-plan.md), oldest
    /// first, with their revisions.
    pub fn widgets(&self, chat: &str) -> Result<Vec<(String, i64, Widget)>> {
        let mut stmt = self.conn.prepare(
            "SELECT widget_id, revision, state_json FROM chat_widgets
             WHERE chat_id=?1 ORDER BY created_at, widget_id",
        )?;
        let rows = stmt.query_map(params![chat], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, revision, json) = row?;
            // A record this build cannot read is skipped, not fatal.
            if let Ok(widget) = serde_json::from_str(&json) {
                out.push((id, revision, widget));
            }
        }
        Ok(out)
    }

    /// One widget of `chat` and its revision.
    pub fn widget(&self, chat: &str, widget: &str) -> Result<Option<(i64, Widget)>> {
        let row: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT revision, state_json FROM chat_widgets WHERE chat_id=?1 AND widget_id=?2",
                params![chat, widget],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        row.map(|(revision, json)| Ok((revision, serde_json::from_str(&json)?))).transpose()
    }

    /// Saves `state` if the widget is still at `expected_revision` (0 to
    /// create it); false when another change came first. The new revision
    /// is `expected_revision + 1`.
    pub fn save_widget(
        &self,
        chat: &str,
        widget: &str,
        expected_revision: i64,
        state: &Widget,
    ) -> Result<bool> {
        let json = serde_json::to_string(state)?;
        let changed = if expected_revision == 0 {
            self.conn.execute(
                "INSERT INTO chat_widgets (chat_id, widget_id, kind, revision, state_json, created_at)
                 VALUES (?1, ?2, ?3, 1, ?4, ?5)
                 ON CONFLICT(chat_id, widget_id) DO NOTHING",
                params![chat, widget, state.kind(), json, now_millis()],
            )?
        } else {
            self.conn.execute(
                "UPDATE chat_widgets SET revision=revision+1, state_json=?3
                 WHERE chat_id=?1 AND widget_id=?2 AND revision=?4",
                params![chat, widget, json, expected_revision],
            )?
        };
        Ok(changed == 1)
    }

    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// The database at `path` for reading only, on a connection of its own:
    /// a long read through it keeps nobody waiting for the shared store. The
    /// file must exist and be up to date ([`Self::open`] has run).
    pub fn open_to_read(path: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok(Self { conn, reports: HashMap::new() })
    }

    /// The same file on a connection of its own ([`Self::open_to_read`]).
    /// `None` when this store is only in memory.
    pub fn reader(&self) -> Option<Self> {
        let path = self.conn.path().filter(|path| !path.is_empty())?;
        Self::open_to_read(Path::new(path)).ok()
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Not waiting for the disk at each save: with the log above the file
        // stays whole whatever happens, and a crash of the app loses nothing
        // (a power cut, at most the last moments). Waiting froze the window
        // for up to 2 s at a click when the disk was busy.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mut store = Self { conn, reports: HashMap::new() };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&mut self) -> Result<()> {
        let done: usize = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(done) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", index + 1)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, path, created_at FROM projects WHERE hidden = 0
             ORDER BY created_at, rowid",
        )?;
        let rows = stmt.query_map([], project_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adding a folder that is already a project returns the existing one; one
    /// the user removed from the list comes back with its chats.
    pub fn add_project(&self, path: &str) -> Result<Project> {
        // Windows folders are the same in any letter case; the exact
        // spelling wins, then one still on the list.
        let same = if cfg!(windows) { "path = ?1 COLLATE NOCASE" } else { "path = ?1" };
        let existing = self
            .conn
            .query_row(
                &format!(
                    "SELECT id, name, path, created_at FROM projects
                     WHERE {same} AND hidden IN (0, ?2)
                     ORDER BY path = ?1 DESC, hidden, created_at LIMIT 1"
                ),
                params![path, PUT_AWAY],
                project_from_row,
            )
            .optional()?;
        if let Some(project) = existing {
            self.conn.execute("UPDATE projects SET hidden = 0 WHERE id = ?1", [&project.id])?;
            return Ok(project);
        }

        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path.to_string());
        let project =
            Project { id: new_id(), name, path: path.to_string(), created_at: now_millis() };
        self.conn.execute(
            "INSERT INTO projects (id, name, path, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![project.id, project.name, project.path, project.created_at],
        )?;
        Ok(project)
    }

    /// A project by id, hidden or not.
    pub fn project(&self, id: &str) -> Result<Option<Project>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, name, path, created_at FROM projects WHERE id = ?1",
                [id],
                project_from_row,
            )
            .optional()?)
    }

    /// Whether the project is a hidden one (the Orchestrator's workspace).
    pub fn is_hidden_project(&self, id: &str) -> Result<bool> {
        let hidden: Option<i64> = self
            .conn
            .query_row("SELECT hidden FROM projects WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        Ok(hidden == Some(1))
    }

    /// The hidden project at `path` (made on first use): a folder chats can
    /// run in that never shows up among the user's projects, like the
    /// Orchestrator's workspace.
    pub fn hidden_project(&self, path: &str, name: &str) -> Result<Project> {
        let existing = self
            .conn
            .query_row(
                "SELECT id, name, path, created_at FROM projects WHERE path = ?1 AND hidden = 1",
                [path],
                project_from_row,
            )
            .optional()?;
        if let Some(project) = existing {
            return Ok(project);
        }
        let project = Project {
            id: new_id(),
            name: name.to_string(),
            path: path.to_string(),
            created_at: now_millis(),
        };
        self.conn.execute(
            "INSERT INTO projects (id, name, path, created_at, hidden) VALUES (?1, ?2, ?3, ?4, 1)",
            params![project.id, project.name, project.path, project.created_at],
        )?;
        Ok(project)
    }

    /// Takes the project off the list. Its chats and their history are kept
    /// and come back when its folder is added again ([`Self::add_project`]).
    pub fn put_project_away(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE projects SET hidden = ?1 WHERE id = ?2 AND hidden = 0",
            params![PUT_AWAY, id],
        )?;
        Ok(())
    }

    /// Deletes the project for good and, by cascade, its chats and their
    /// events. Files on disk are untouched. The app's "Remove project" uses
    /// [`Self::put_project_away`], which loses nothing.
    pub fn remove_project(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM projects WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Chats that are not archived, oldest first, in projects the user sees.
    pub fn list_chats(&self) -> Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE archived = 0 AND {VISIBLE_PROJECT}
             ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([], chat_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Archived chats that still own a git worktree, oldest first, in
    /// projects the user sees (so the worktree can be removed from the UI).
    pub fn archived_worktree_chats(&self) -> Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE archived = 1 AND workspace_mode = ?1
             AND {VISIBLE_PROJECT} ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([WorkspaceMode::Worktree.as_str()], chat_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Archived chats, most recently touched first, in projects the user sees.
    pub fn archived_chats(&self) -> Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE archived = 1 AND {VISIBLE_PROJECT}
             ORDER BY updated_at DESC, rowid DESC"
        ))?;
        let rows = stmt.query_map([], chat_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// One project's chats that are not archived, oldest first (hidden projects too).
    pub fn chats_in_project(&self, project_id: &str) -> Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE archived = 0 AND project_id = ?1
             ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([project_id], chat_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A chat by id, archived or not, in any project.
    pub fn chat(&self, id: &str) -> Result<Option<Chat>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {CHAT_COLUMNS} FROM chats WHERE id = ?1"),
                [id],
                chat_from_row,
            )
            .optional()?)
    }

    /// Records who started the chat and from which chat.
    pub fn set_chat_origin(
        &self,
        chat_id: &str,
        origin: ChatOrigin,
        parent_chat_id: Option<&str>,
    ) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE chats SET origin = ?1, parent_chat_id = ?2 WHERE id = ?3",
            params![origin.as_str(), parent_chat_id, chat_id],
        )?;
        if changed == 0 {
            return Err(StoreError::UnknownChat(chat_id.to_string()));
        }
        Ok(())
    }

    /// How many chats (archived too) `parent_chat_id` started with this origin.
    pub fn count_children(&self, parent_chat_id: &str, origin: ChatOrigin) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM chats WHERE parent_chat_id = ?1 AND origin = ?2",
            params![parent_chat_id, origin.as_str()],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Ids of the chats (archived too) `parent_chat_id` started with this origin.
    pub fn children(&self, parent_chat_id: &str, origin: ChatOrigin) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM chats WHERE parent_chat_id = ?1 AND origin = ?2 ORDER BY rowid",
        )?;
        let rows = stmt.query_map(params![parent_chat_id, origin.as_str()], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every chat's place in the chat tree (archived ones and hidden
    /// projects too), oldest first.
    pub fn chat_links(&self) -> Result<Vec<ChatLink>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, parent_chat_id, origin, archived FROM chats ORDER BY created_at, rowid",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ChatLink {
                id: r.get(0)?,
                project_id: r.get(1)?,
                parent_chat_id: r.get(2)?,
                origin: ChatOrigin::parse(&r.get::<_, String>(3)?),
                archived: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The chat's sub-chats (not archived), oldest first.
    pub fn subchats(&self, parent_chat_id: &str) -> Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE parent_chat_id = ?1 AND archived = 0
             AND origin IN ('subchat', 'subchat-user') ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([parent_chat_id], chat_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Where the sub-chat's latest result stands (`None`: no finished turn yet).
    pub fn result_state(&self, chat_id: &str) -> Result<Option<ResultState>> {
        let state: Option<Option<String>> = self
            .conn
            .query_row("SELECT result_state FROM chats WHERE id = ?1", [chat_id], |r| r.get(0))
            .optional()?;
        Ok(state.flatten().as_deref().and_then(ResultState::parse))
    }

    pub fn set_result_state(&self, chat_id: &str, state: Option<ResultState>) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET result_state = ?1 WHERE id = ?2",
            params![state.map(ResultState::as_str), chat_id],
        )?;
        Ok(())
    }

    /// Ids of the chat's sub-chats (not archived) whose result is in `state`.
    pub fn subchats_in_state(
        &self,
        parent_chat_id: &str,
        state: ResultState,
    ) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM chats WHERE parent_chat_id = ?1 AND result_state = ?2 AND archived = 0
             ORDER BY created_at, rowid",
        )?;
        let rows = stmt.query_map(params![parent_chat_id, state.as_str()], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The project's chosen avatar ("builtin:<n>" or "file:<path>"), if any.
    pub fn project_avatar(&self, project_id: &str) -> Result<Option<String>> {
        let avatar: Option<Option<String>> = self
            .conn
            .query_row("SELECT avatar FROM projects WHERE id = ?1", [project_id], |r| r.get(0))
            .optional()?;
        Ok(avatar.flatten().filter(|a| !a.is_empty()))
    }

    /// Sets (or with `None` clears) the project's avatar.
    pub fn set_project_avatar(&self, project_id: &str, avatar: Option<&str>) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE projects SET avatar = ?1 WHERE id = ?2",
            params![avatar, project_id],
        )?;
        if changed == 0 {
            return Err(StoreError::UnknownProject(project_id.to_string()));
        }
        Ok(())
    }

    /// Every project's chosen avatar, by project id.
    pub fn project_avatars(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, avatar FROM projects WHERE avatar IS NOT NULL AND avatar != ''")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Puts a chat in the same worktree as another (a handoff continuing on
    /// the same branch). A shared source leaves the chat shared.
    pub fn share_workspace(&self, chat_id: &str, with_chat_id: &str) -> Result<()> {
        let source = self.chat_workspace(with_chat_id)?;
        match (source.mode, source.worktree_path, source.branch) {
            (WorkspaceMode::Worktree, Some(path), Some(branch)) if source.external => {
                self.set_chat_external_worktree(chat_id, &path, &branch)
            }
            (WorkspaceMode::Worktree, Some(path), Some(branch)) => {
                self.set_chat_worktree(chat_id, &path, &branch)
            }
            _ => self.clear_chat_worktree(chat_id),
        }
    }

    /// Other chats (archived ones included) recorded in the worktree at
    /// `path`, with their planet names.
    pub fn chats_in_worktree(&self, path: &Path, except_chat_id: &str) -> Result<Vec<Chat>> {
        let Some(path) = path.to_str() else { return Ok(Vec::new()) };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE workspace_mode = ?1
               AND lower(worktree_path) = lower(?2) AND id != ?3 ORDER BY created_at"
        ))?;
        let rows = stmt.query_map(
            params![WorkspaceMode::Worktree.as_str(), path, except_chat_id],
            chat_from_row,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every worktree folder recorded on a chat, with whether it is the user's own.
    pub fn recorded_worktrees(&self) -> Result<Vec<(PathBuf, bool)>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT worktree_path, worktree_external FROM chats
             WHERE workspace_mode = ?1 AND worktree_path IS NOT NULL",
        )?;
        let rows = stmt.query_map([WorkspaceMode::Worktree.as_str()], |r| {
            Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, i64>(1)? != 0))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ----- Handoffs -----

    pub fn add_handoff(&self, new: NewHandoff) -> Result<Handoff> {
        let handoff = Handoff {
            id: new_id(),
            from_chat_id: Some(new.from_chat_id),
            to_chat_id: Some(new.to_chat_id),
            brief_md: new.brief_md,
            files: new.files,
            status: HandoffStatus::Sent,
            created_at: now_millis(),
        };
        self.conn.execute(
            "INSERT INTO handoffs (id, from_chat_id, to_chat_id, brief_md, files_json, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                handoff.id,
                handoff.from_chat_id,
                handoff.to_chat_id,
                handoff.brief_md,
                serde_json::to_string(&handoff.files)?,
                handoff.status.as_str(),
                handoff.created_at
            ],
        )?;
        Ok(handoff)
    }

    pub fn handoff(&self, id: &str) -> Result<Option<Handoff>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {HANDOFF_COLUMNS} FROM handoffs WHERE id = ?1"),
                [id],
                handoff_from_row,
            )
            .optional()?)
    }

    /// Handoffs a chat made or received, oldest first.
    pub fn handoffs_for_chat(&self, chat_id: &str) -> Result<Vec<Handoff>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {HANDOFF_COLUMNS} FROM handoffs WHERE from_chat_id = ?1 OR to_chat_id = ?1
             ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([chat_id], handoff_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Moves the chat's still-`sent` incoming handoffs to `status`.
    pub fn finish_handoffs_to(&self, chat_id: &str, status: HandoffStatus) -> Result<()> {
        self.conn.execute(
            "UPDATE handoffs SET status = ?1 WHERE to_chat_id = ?2 AND status = 'sent'",
            params![status.as_str(), chat_id],
        )?;
        Ok(())
    }

    /// Handoffs to the chat that are still `sent` (it has not finished a turn on them).
    pub fn pending_handoffs_to(&self, chat_id: &str) -> Result<Vec<Handoff>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {HANDOFF_COLUMNS} FROM handoffs WHERE to_chat_id = ?1 AND status = 'sent'
             ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([chat_id], handoff_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_handoff_status(&self, id: &str, status: HandoffStatus) -> Result<()> {
        self.conn.execute(
            "UPDATE handoffs SET status = ?1 WHERE id = ?2",
            params![status.as_str(), id],
        )?;
        Ok(())
    }

    /// Creates a chat named after the first planet not used by an active chat.
    pub fn create_chat(&mut self, project_id: &str, agent_id: &str) -> Result<Chat> {
        let tx = self.conn.transaction()?;

        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?1)",
            [project_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::UnknownProject(project_id.to_string()));
        }

        let in_use: Vec<String> = {
            let mut stmt = tx.prepare("SELECT planet_name FROM chats WHERE archived = 0")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };

        let now = now_millis();
        let chat = Chat {
            id: new_id(),
            project_id: project_id.to_string(),
            planet_name: next_planet_name(&in_use),
            title: None,
            agent_id: agent_id.to_string(),
            model: None,
            effort: None,
            mode: PermissionMode::default(),
            status: ChatStatus::Idle,
            workspace: WorkspaceMode::Shared,
            branch: None,
            pinned: false,
            archived: false,
            created_at: now,
            updated_at: now,
            parent_chat_id: None,
            origin: ChatOrigin::User,
        };
        tx.execute(
            "INSERT INTO chats (id, project_id, planet_name, agent_id, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                chat.id,
                chat.project_id,
                chat.planet_name,
                chat.agent_id,
                chat.status.as_str(),
                now,
                now
            ],
        )?;
        tx.commit()?;
        Ok(chat)
    }

    pub fn rename_chat(&self, id: &str, title: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET title = ?1, updated_at = ?2 WHERE id = ?3",
            params![title, now_millis(), id],
        )?;
        Ok(())
    }

    pub fn set_chat_status(&self, id: &str, status: ChatStatus) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), now_millis(), id],
        )?;
        Ok(())
    }

    /// The CLI's own session id for this chat, used to resume it later.
    pub fn native_session_id(&self, chat_id: &str) -> Result<Option<String>> {
        let id = self
            .conn
            .query_row("SELECT native_session_id FROM chats WHERE id = ?1", [chat_id], |r| {
                r.get::<_, Option<String>>(0)
            })
            .optional()?;
        Ok(id.flatten())
    }

    pub fn set_native_session_id(&self, chat_id: &str, native_id: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET native_session_id = ?1 WHERE id = ?2",
            params![native_id, chat_id],
        )?;
        Ok(())
    }

    /// No agent survives an app restart, so chats left "queued", "running" or "waiting"
    /// by the previous run go back to idle. Returns how many were reset.
    pub fn reset_active_statuses(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE chats SET status = 'idle' WHERE status IN ('queued', 'running', 'waiting')",
            [],
        )?)
    }

    /// Chats whose event log still ends a turn in progress (last status
    /// "queued", "running" or "waiting") from a run that is gone get an
    /// "idle" status event. Without it a reopened chat looked busy: a new
    /// message showed as "will read this next" and Esc or "Send now"
    /// stopped the turn that message had started. Returns the chats ended.
    pub fn end_stale_turns(&mut self) -> Result<Vec<String>> {
        let ids: Vec<String> = {
            let mut chats = self.conn.prepare("SELECT id FROM chats")?;
            chats.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let mut ended = Vec::new();
        for id in ids {
            let last: Option<String> = self
                .conn
                .query_row(
                    "SELECT payload FROM events WHERE chat_id = ?1 AND type = 'status'
                     ORDER BY seq DESC LIMIT 1",
                    [&id],
                    |r| r.get(0),
                )
                .optional()?;
            let busy =
                last.and_then(|p| serde_json::from_str::<AgentEvent>(&p).ok()).is_some_and(|e| {
                    matches!(
                        e,
                        AgentEvent::Status {
                            status: ChatStatus::Queued | ChatStatus::Running | ChatStatus::Waiting
                        }
                    )
                });
            if busy {
                self.append_event(&id, &AgentEvent::Status { status: ChatStatus::Idle })?;
                ended.push(id);
            }
        }
        Ok(ended)
    }

    /// The agent, model, reasoning effort and permission mode a chat uses from
    /// its next message on.
    pub fn set_chat_settings(
        &self,
        chat_id: &str,
        agent_id: &str,
        model: Option<&str>,
        effort: Option<&str>,
        mode: PermissionMode,
    ) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE chats SET agent_id = ?1, model = ?2, effort = ?3, mode = ?4, updated_at = ?5
             WHERE id = ?6",
            params![agent_id, model, effort, mode.as_str(), now_millis(), chat_id],
        )?;
        if changed == 0 {
            return Err(StoreError::UnknownChat(chat_id.to_string()));
        }
        Ok(())
    }

    /// Archiving frees the chat's planet name for reuse.
    /// "Keep on top": a pinned chat is listed first in its project and is
    /// never archived by itself.
    pub fn set_chat_pinned(&self, id: &str, pinned: bool) -> Result<()> {
        self.conn.execute("UPDATE chats SET pinned = ?1 WHERE id = ?2", params![pinned, id])?;
        Ok(())
    }

    pub fn archive_chat(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET archived = 1, updated_at = ?1 WHERE id = ?2",
            params![now_millis(), id],
        )?;
        Ok(())
    }

    /// Brings an archived chat back into its project's list. If an active chat
    /// took its planet name meanwhile, it gets the next free one. Returns the
    /// chat as it now is.
    pub fn unarchive_chat(&mut self, id: &str) -> Result<Chat> {
        let tx = self.conn.transaction()?;
        let name: Option<String> = tx
            .query_row("SELECT planet_name FROM chats WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        let Some(name) = name else {
            return Err(StoreError::UnknownChat(id.to_string()));
        };
        let in_use: Vec<String> = {
            let mut stmt =
                tx.prepare("SELECT planet_name FROM chats WHERE archived = 0 AND id <> ?1")?;
            let rows = stmt.query_map([id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let name = if in_use.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            next_planet_name(&in_use)
        } else {
            name
        };
        tx.execute(
            "UPDATE chats SET archived = 0, planet_name = ?1, updated_at = ?2 WHERE id = ?3",
            params![name, now_millis(), id],
        )?;
        tx.commit()?;
        self.chat(id)?.ok_or_else(|| StoreError::UnknownChat(id.to_string()))
    }

    /// Deletes a chat for good: its row, its whole event log, its turn
    /// numbers and the settings kept under its id (`<name>:<chat id>`).
    /// Sub-chats stay (their parent link is cleared), handoffs lose the link.
    pub fn delete_chat(&mut self, id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM events WHERE chat_id = ?1", [id])?;
        tx.execute("DELETE FROM turn_metrics WHERE chat_id = ?1", [id])?;
        let changed = tx.execute("DELETE FROM chats WHERE id = ?1", [id])?;
        if changed == 0 {
            return Err(StoreError::UnknownChat(id.to_string()));
        }
        // Chat ids are random, so a key that ends with one is that chat's.
        tx.execute(
            "DELETE FROM settings
             WHERE length(key) > length(?1) AND substr(key, -length(?1)) = ?1",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes up to `most` of the chat's events before `seq` (newest first)
    /// and says how many went. What was used (tokens) and the names of its
    /// sessions stay, without a word of what was said.
    pub fn erase_events(&self, chat_id: &str, seq: i64, most: usize) -> Result<usize> {
        // Overwritten in the file too, not only marked as free.
        self.conn.pragma_update(None, "secure_delete", "ON")?;
        let gone = self.conn.execute(
            "DELETE FROM events WHERE chat_id = ?1 AND seq IN (
                 SELECT seq FROM events WHERE chat_id = ?1 AND seq < ?2
                 AND type NOT IN ('usage', 'account-exhausted', 'session-ready')
                 ORDER BY seq DESC LIMIT ?3)",
            params![chat_id, seq, most as i64],
        );
        self.conn.pragma_update(None, "secure_delete", "OFF")?;
        Ok(gone?)
    }

    /// Whether an event of this kind in any other chat mentions `text` (a
    /// fork holds copies of its source's messages, so it names the same files).
    pub fn mentioned_in_other_chat(&self, chat_id: &str, kind: &str, text: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM events
             WHERE type = ?1 AND chat_id != ?2 AND instr(payload, ?3) > 0)",
            [kind, chat_id, text],
            |r| r.get(0),
        )?)
    }

    /// The values of every setting whose key starts with `prefix`, with the keys.
    pub fn settings_starting(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM settings WHERE substr(key, 1, length(?1)) = ?1")?;
        let rows = stmt.query_map([prefix], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Records that the chat now works in its own git worktree on `branch`.
    pub fn set_chat_worktree(
        &self,
        chat_id: &str,
        worktree_path: &Path,
        branch: &str,
    ) -> Result<()> {
        self.write_chat_worktree(chat_id, worktree_path, branch, false)
    }

    /// Records that the chat works in the user's own worktree (one Bhippi
    /// did not create and never deletes) on `branch`.
    pub fn set_chat_external_worktree(
        &self,
        chat_id: &str,
        worktree_path: &Path,
        branch: &str,
    ) -> Result<()> {
        self.write_chat_worktree(chat_id, worktree_path, branch, true)
    }

    fn write_chat_worktree(
        &self,
        chat_id: &str,
        worktree_path: &Path,
        branch: &str,
        external: bool,
    ) -> Result<()> {
        let path = worktree_path
            .to_str()
            .ok_or_else(|| StoreError::NonUnicodePath(worktree_path.to_path_buf()))?;
        let changed = self.conn.execute(
            "UPDATE chats SET workspace_mode = ?1, worktree_path = ?2, branch = ?3, updated_at = ?4,
                    worktree_external = ?6
             WHERE id = ?5",
            params![
                WorkspaceMode::Worktree.as_str(),
                path,
                branch,
                now_millis(),
                chat_id,
                i64::from(external)
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::UnknownChat(chat_id.to_string()));
        }
        Ok(())
    }

    /// Puts the chat back in the shared project folder (after its worktree was removed).
    pub fn clear_chat_worktree(&self, chat_id: &str) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE chats SET workspace_mode = ?1, worktree_path = NULL, branch = NULL, updated_at = ?2,
                    worktree_external = 0
             WHERE id = ?3",
            params![WorkspaceMode::Shared.as_str(), now_millis(), chat_id],
        )?;
        if changed == 0 {
            return Err(StoreError::UnknownChat(chat_id.to_string()));
        }
        Ok(())
    }

    /// The chat's workspace, archived or not.
    pub fn chat_workspace(&self, chat_id: &str) -> Result<ChatWorkspace> {
        self.conn
            .query_row(
                "SELECT workspace_mode, worktree_path, branch, worktree_external FROM chats
                 WHERE id = ?1",
                [chat_id],
                |r| {
                    Ok(ChatWorkspace {
                        mode: WorkspaceMode::parse(&r.get::<_, String>(0)?),
                        worktree_path: r.get::<_, Option<String>>(1)?.map(PathBuf::from),
                        branch: r.get(2)?,
                        external: r.get::<_, i64>(3)? != 0,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::UnknownChat(chat_id.to_string()))
    }

    /// How many chats in the project are not archived.
    pub fn count_active_chats_in_project(&self, project_id: &str) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM chats WHERE project_id = ?1 AND archived = 0",
            [project_id],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Appends to the chat's event log and returns the event's sequence number.
    pub fn append_event(&mut self, chat_id: &str, event: &AgentEvent) -> Result<i64> {
        self.append_from(chat_id, event, None)
    }

    /// A live session may still report usage after the picker has changed.
    ///
    /// A running tool reports its whole output so far again and again. Only
    /// its newest report is kept: all of them were 3.1 GB of a 4.2 GB database.
    pub fn append_from(
        &mut self,
        chat_id: &str,
        event: &AgentEvent,
        source: Option<(&str, Option<&str>, Option<&str>)>,
    ) -> Result<i64> {
        let payload = serde_json::to_string(event)?;
        let tx = self.conn.transaction()?;
        let seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE chat_id = ?1",
            [chat_id],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO events (chat_id, seq, type, payload, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![chat_id, seq, event.type_name(), payload, now_millis()],
        )?;
        if matches!(event, AgentEvent::Usage { .. } | AgentEvent::AccountExhausted { .. }) {
            if let Some((agent, model, account)) = source {
                tx.execute("UPDATE events SET source_agent=?3, source_model=?4, source_account=?5 WHERE chat_id=?1 AND seq=?2",params![chat_id,seq,agent,model,account])?;
            } else {
                tx.execute("UPDATE events SET (source_agent, source_model, source_account) = (SELECT agent_id,model,account_id FROM chats WHERE id=?1) WHERE chat_id=?1 AND seq=?2",params![chat_id,seq])?;
            }
        }
        let report = tool_report(event).map(|(task, call, ended)| {
            ((chat_id.to_owned(), task.map(str::to_owned), call.to_owned()), ended)
        });
        // The last report outlives the tool's end, which may carry no output.
        if let Some((key, false)) = &report
            && let Some(old) = self.reports.get(key)
        {
            tx.prepare_cached("DELETE FROM events WHERE chat_id = ?1 AND seq = ?2 AND type = ?3")?
                .execute(params![chat_id, old, event.type_name()])?;
        }
        tx.commit()?;
        match report {
            Some((key, true)) => drop(self.reports.remove(&key)),
            Some((key, false)) => drop(self.reports.insert(key, seq)),
            None => {}
        }
        Ok(seq)
    }

    /// Appends many events in one transaction (imports and benchmarks) and
    /// returns the last sequence number.
    pub fn append_events(&mut self, chat_id: &str, events: &[AgentEvent]) -> Result<i64> {
        let tx = self.conn.transaction()?;
        let mut seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM events WHERE chat_id = ?1",
            [chat_id],
            |r| r.get(0),
        )?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO events (chat_id, seq, type, payload, ts, source_agent, source_model, source_account)
                 SELECT ?1, ?2, ?3, ?4, ?5, agent_id, model, account_id FROM chats WHERE id=?1",
            )?;
            let ts = now_millis();
            for event in events {
                seq += 1;
                let payload = serde_json::to_string(event)?;
                insert.execute(params![chat_id, seq, event.type_name(), payload, ts])?;
            }
        }
        tx.commit()?;
        Ok(seq)
    }

    /// Events of the given types stored at or after `since_millis` (Unix ms),
    /// across all chats, oldest first, with their chat id. Undecodable rows are skipped.
    pub fn events_since(
        &self,
        since_millis: i64,
        types: &[&str],
    ) -> Result<Vec<(String, AgentEvent)>> {
        if types.is_empty() {
            return Ok(Vec::new());
        }
        // Filtered in SQL through the type-and-time index, so other events
        // (a long chat's replies and tool output) are never read back here.
        let marks = vec!["?"; types.len()].join(", ");
        let sql = format!(
            "SELECT chat_id, payload FROM events WHERE type IN ({marks}) AND ts >= ? \
             ORDER BY ts, chat_id, seq"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut values: Vec<rusqlite::types::Value> =
            types.iter().map(|t| rusqlite::types::Value::Text((*t).to_string())).collect();
        values.push(rusqlite::types::Value::Integer(since_millis));
        let rows = stmt.query_map(rusqlite::params_from_iter(values), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut events = Vec::new();
        for row in rows {
            let (chat_id, payload) = row?;
            if let Ok(event) = serde_json::from_str(&payload) {
                events.push((chat_id, event));
            }
        }
        Ok(events)
    }

    /// The sequence number of the chat's newest stored event, 0 when it has none.
    pub fn last_event_seq(&self, chat_id: &str) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM events WHERE chat_id = ?1",
            [chat_id],
            |r| r.get(0),
        )?)
    }

    /// The chat's events in order. A row that no longer decodes (written by a
    /// newer version) is skipped rather than failing the whole chat.
    pub fn list_events(&self, chat_id: &str) -> Result<Vec<AgentEvent>> {
        let mut stmt =
            self.conn.prepare("SELECT payload FROM events WHERE chat_id = ?1 ORDER BY seq")?;
        let rows = stmt.query_map([chat_id], |r| r.get::<_, String>(0))?;
        let mut events = Vec::new();
        for payload in rows {
            if let Ok(event) = serde_json::from_str(&payload?) {
                events.push(event);
            }
        }
        Ok(events)
    }

    /// The chat's events in order, each with the time it was stored (Unix
    /// ms), for turn durations and time dividers. Undecodable rows are skipped.
    pub fn list_events_timed(&self, chat_id: &str) -> Result<Vec<(AgentEvent, i64)>> {
        let mut stmt =
            self.conn.prepare("SELECT payload, ts FROM events WHERE chat_id = ?1 ORDER BY seq")?;
        let rows =
            stmt.query_map([chat_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        let mut events = Vec::new();
        for row in rows {
            let (payload, ts) = row?;
            if let Ok(event) = serde_json::from_str(&payload) {
                events.push((event, ts));
            }
        }
        Ok(events)
    }

    /// [`Self::list_events_timed`] from event `from` on (its sequence
    /// number), for showing a chat. A running tool reports its whole output
    /// so far again and again; only the last few reports of each run of them
    /// are read (they were 2 GB of one long chat, for 8 MB that shows).
    pub fn list_events_timed_from(
        &self,
        chat_id: &str,
        from: i64,
    ) -> Result<Vec<(AgentEvent, i64)>> {
        self.events_shown(chat_id, from, i64::MAX)
    }

    /// The chat's events in order without the tool reports that later ones
    /// replaced: all that anything reading a conversation needs.
    pub fn conversation_events(&self, chat_id: &str) -> Result<Vec<AgentEvent>> {
        let events = self.events_shown(chat_id, 0, i64::MAX)?;
        Ok(events.into_iter().map(|(event, _)| event).collect())
    }

    /// The events from `from` up to (not including) `before`, without the
    /// tool reports that later ones replaced.
    fn events_shown(
        &self,
        chat_id: &str,
        from: i64,
        before: i64,
    ) -> Result<Vec<(AgentEvent, i64)>> {
        // Tools running side by side take turns reporting: one is not enough.
        const REPORTS_KEPT: usize = 4;
        let mut kept = Vec::new();
        let mut stmt = self.conn.prepare(
            "SELECT seq, type = 'tool-update' FROM events WHERE chat_id = ?1 AND seq >= ?2
             AND seq < ?3 ORDER BY seq DESC",
        )?;
        let mut run = 0;
        for row in stmt.query_map(params![chat_id, from, before], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (seq, report): (i64, bool) = row?;
            run = if report { run + 1 } else { 0 };
            if run <= REPORTS_KEPT {
                kept.push(seq);
            }
        }
        let mut stmt =
            self.conn.prepare("SELECT payload, ts FROM events WHERE chat_id = ?1 AND seq = ?2")?;
        let mut events = Vec::with_capacity(kept.len());
        for seq in kept.into_iter().rev() {
            let (payload, ts): (String, i64) =
                stmt.query_row(params![chat_id, seq], |r| Ok((r.get(0)?, r.get(1)?)))?;
            if let Ok(event) = serde_json::from_str(&payload) {
                events.push((event, ts));
            }
        }
        Ok(events)
    }

    /// The chat's newest `count` events, oldest first, for a line on what it
    /// did last. Streamed tool output and thoughts are left out: they can be
    /// gigabytes of a chat and never are that line.
    pub fn recent_events(&self, chat_id: &str, count: usize) -> Result<Vec<AgentEvent>> {
        let mut stmt = self.conn.prepare(
            "SELECT payload FROM events
             WHERE chat_id = ?1 AND type NOT IN ('tool-update', 'thinking-delta')
             ORDER BY seq DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![chat_id, count as i64], |r| r.get::<_, String>(0))?;
        let mut events = Vec::new();
        for payload in rows {
            if let Ok(event) = serde_json::from_str(&payload?) {
                events.push(event);
            }
        }
        events.reverse();
        Ok(events)
    }

    /// Where the conversation the chat shows starts: its last `/clear` marker,
    /// or 0 when it was never cleared. Nothing before it needs reading to
    /// open the chat.
    pub fn conversation_start(&self, chat_id: &str) -> Result<i64> {
        // The unary plus keeps SQLite on the small index by type: a long
        // chat has hundreds of thousands of events and a handful of these.
        let mut before = i64::MAX;
        loop {
            let cleared: i64 = self.conn.query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM events
                 WHERE type = 'conversation-cleared' AND +chat_id = ?1 AND seq < ?2",
                params![chat_id, before],
                |r| r.get(0),
            )?;
            let start = self.whole_rewinds(chat_id, cleared)?;
            if start == cleared {
                return Ok(start);
            }
            // A rewind took that `/clear` back too: the one before it counts.
            before = start;
        }
    }

    /// Where to read from to show about `turns` more messages of the user
    /// before event `before`. `None`: nothing was said before it. The flag
    /// says whether there is still more before that.
    pub fn earlier_start(
        &self,
        chat_id: &str,
        before: i64,
        turns: usize,
    ) -> Result<Option<(i64, bool)>> {
        let mut stmt = self.conn.prepare(
            "SELECT seq FROM events WHERE type = 'user-message' AND +chat_id = ?1 AND seq < ?2
             ORDER BY seq DESC LIMIT ?3",
        )?;
        let found: Vec<i64> = stmt
            .query_map(params![chat_id, before, turns.max(1) as i64 + 1], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if found.is_empty() {
            return Ok(None);
        }
        if found.len() <= turns.max(1) {
            return Ok(Some((0, false)));
        }
        let start = self.whole_rewinds(chat_id, found[turns.max(1) - 1])?;
        Ok(Some((start, start > 0)))
    }

    /// `start`, or earlier when a rewind after it took back a message from
    /// before it: read from `start` alone, what that rewind removed would show.
    fn whole_rewinds(&self, chat_id: &str, mut start: i64) -> Result<i64> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, payload FROM events
             WHERE type = 'conversation-rewound' AND +chat_id = ?1 ORDER BY seq DESC",
        )?;
        let rewinds: Vec<(i64, String)> = stmt
            .query_map([chat_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (seq, payload) in rewinds {
            if seq < start {
                break;
            }
            let Ok(AgentEvent::ConversationRewound { message_id, error: None }) =
                serde_json::from_str(&payload)
            else {
                continue;
            };
            let message: Option<i64> = self
                .conn
                .query_row(
                    "SELECT MAX(seq) FROM events WHERE type = 'user-message' AND +chat_id = ?1
                     AND seq < ?2 AND json_extract(payload, '$.message_id') = ?3",
                    params![chat_id, seq, message_id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if let Some(message) = message {
                start = start.min(message);
            }
        }
        Ok(start)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Every setting, sorted by key (for diagnostics).
    pub fn list_settings(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings ORDER BY key")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Forgets a setting, so its default applies again.
    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Keeps an account's latest plan-limits reading under `key`
    /// ([`bhippi_protocol::limits_key`]). A reading without windows only
    /// updates the plan of the one kept.
    pub fn set_usage_limits(&self, key: &str, snapshot: &LimitsSnapshot) -> Result<()> {
        let mut snapshot = snapshot.clone();
        if snapshot.windows.is_empty() {
            let Some(old) = self.usage_limits(key)? else { return Ok(()) };
            snapshot.windows = old.windows;
            snapshot.plan = snapshot.plan.or(old.plan);
        }
        let text = serde_json::to_string(&snapshot)?;
        self.set_setting(&format!("{LIMITS_PREFIX}{key}"), &text)
    }

    /// The latest plan-limits reading kept under `key`, if any (an
    /// unreadable one counts as none).
    pub fn usage_limits(&self, key: &str) -> Result<Option<LimitsSnapshot>> {
        Ok(self
            .get_setting(&format!("{LIMITS_PREFIX}{key}"))?
            .and_then(|text| serde_json::from_str(&text).ok()))
    }

    pub fn clear_account_limits(&self, account: &Account) -> Result<()> {
        for key in bhippi_protocol::limits_keys(
            &account.agent_id,
            Some((&account.id, account.kind == AccountKind::Default)),
        ) {
            self.delete_setting(&format!("{LIMITS_PREFIX}{key}"))?;
        }
        Ok(())
    }

    /// Every kept plan-limits reading, by key.
    pub fn all_usage_limits(&self) -> Result<Vec<(String, LimitsSnapshot)>> {
        let mut stmt =
            self.conn.prepare("SELECT key, value FROM settings WHERE key LIKE ?1 ORDER BY key")?;
        let rows = stmt.query_map([format!("{LIMITS_PREFIX}%")], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (key, text) = row?;
            if let (Some(key), Ok(snapshot)) =
                (key.strip_prefix(LIMITS_PREFIX), serde_json::from_str(&text))
            {
                out.push((key.to_owned(), snapshot));
            }
        }
        Ok(out)
    }

    /// The chat's events stored after sequence number `after_seq`, in order.
    pub fn events_after(&self, chat_id: &str, after_seq: i64) -> Result<Vec<AgentEvent>> {
        let mut stmt = self
            .conn
            .prepare("SELECT payload FROM events WHERE chat_id = ?1 AND seq > ?2 ORDER BY seq")?;
        let rows = stmt.query_map(params![chat_id, after_seq], |r| r.get::<_, String>(0))?;
        let mut events = Vec::new();
        for payload in rows {
            if let Ok(event) = serde_json::from_str(&payload?) {
                events.push(event);
            }
        }
        Ok(events)
    }

    /// The newest `limit` messages the user sent, in any chat, oldest first
    /// (the composer's typing suggestions learn the user's wording from them).
    pub fn recent_user_texts(&self, limit: usize) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT payload FROM events WHERE type = 'user-message' ORDER BY ts DESC, seq DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| r.get::<_, String>(0))?;
        let mut texts = Vec::new();
        for payload in rows {
            if let Ok(AgentEvent::UserMessage { text, .. }) = serde_json::from_str(&payload?) {
                texts.push(text);
            }
        }
        texts.reverse();
        Ok(texts)
    }

    /// The chat's events of one type (`AgentEvent::type_name`), in order.
    pub fn events_of_type(&self, chat_id: &str, type_name: &str) -> Result<Vec<AgentEvent>> {
        let mut stmt = self
            .conn
            .prepare("SELECT payload FROM events WHERE chat_id = ?1 AND type = ?2 ORDER BY seq")?;
        let rows = stmt.query_map(params![chat_id, type_name], |r| r.get::<_, String>(0))?;
        let mut events = Vec::new();
        for payload in rows {
            if let Ok(event) = serde_json::from_str(&payload?) {
                events.push(event);
            }
        }
        Ok(events)
    }

    /// The chat's events stored before sequence number `before_seq`, in order.
    pub fn events_before(&self, chat_id: &str, before_seq: i64) -> Result<Vec<AgentEvent>> {
        let events = self.events_shown(chat_id, 0, before_seq)?;
        Ok(events.into_iter().map(|(event, _)| event).collect())
    }
}

/// One stored usage report (a turn's tokens and cost, as the agent's CLI
/// reported them) with the chat it came from. Reports that carry only a
/// context reading are left out.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageRow {
    /// Unix milliseconds.
    pub ts: i64,
    pub chat_id: String,
    pub project_id: String,
    pub agent_id: String,
    /// The chat's chosen model (`None`: the agent's default).
    pub model: Option<String>,
    /// The account the chat runs on now.
    pub account_id: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    /// What the CLI said the turn cost, when it says.
    pub cost_usd: Option<f64>,
}

/// An account running out (`account-exhausted`), for the Usage panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitHit {
    /// Unix milliseconds.
    pub ts: i64,
    pub agent_id: String,
    pub account_id: Option<String>,
}

/// Usage: the token and cost reports and limit hits the Usage panel sums.
impl Store {
    /// Usage reports stored at or after `since_millis`, oldest first. Read
    /// through the type-and-time index (`events_by_type_ts`), so a long
    /// history of other events costs nothing here.
    pub fn usage_since(&self, since_millis: i64) -> Result<Vec<UsageRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.ts, e.chat_id, c.project_id, COALESCE(e.source_agent, c.agent_id), CASE WHEN e.source_agent IS NULL THEN c.model ELSE e.source_model END, CASE WHEN e.source_agent IS NULL THEN c.agent_id || ':unknown' ELSE e.source_account END, e.payload
             FROM events e JOIN chats c ON c.id = e.chat_id
             WHERE e.type = 'usage' AND e.ts >= ?1
             ORDER BY e.ts, e.chat_id, e.seq",
        )?;
        let rows = stmt.query_map([since_millis], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (ts, chat_id, project_id, agent_id, model, account_id, payload) = row?;
            let Ok(AgentEvent::Usage {
                input_tokens, output_tokens, cache_tokens, cost_usd, ..
            }) = serde_json::from_str(&payload)
            else {
                continue;
            };
            if input_tokens.is_none()
                && output_tokens.is_none()
                && cache_tokens.is_none()
                && cost_usd.is_none()
            {
                continue;
            }
            out.push(UsageRow {
                ts,
                chat_id,
                project_id,
                agent_id,
                model,
                account_id,
                input_tokens: input_tokens.unwrap_or(0),
                output_tokens: output_tokens.unwrap_or(0),
                cache_tokens: cache_tokens.unwrap_or(0),
                cost_usd,
            });
        }
        Ok(out)
    }

    /// Accounts that ran out at or after `since_millis`, oldest first.
    pub fn limit_hits_since(&self, since_millis: i64) -> Result<Vec<LimitHit>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.ts, COALESCE(e.source_agent, c.agent_id), CASE WHEN e.source_agent IS NULL THEN c.agent_id || ':unknown' ELSE e.source_account END
             FROM events e JOIN chats c ON c.id = e.chat_id
             WHERE e.type = 'account-exhausted' AND e.ts >= ?1
             ORDER BY e.ts",
        )?;
        let rows = stmt.query_map([since_millis], |r| {
            Ok(LimitHit { ts: r.get(0)?, agent_id: r.get(1)?, account_id: r.get(2)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

/// Accounts: several sign-ins per agent, and the settings for switching between them.
impl Store {
    /// The agent's accounts in the user's order; every agent's when `agent_id` is `None`.
    pub fn list_accounts(&self, agent_id: Option<&str>) -> Result<Vec<Account>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE ?1 IS NULL OR agent_id = ?1
             ORDER BY agent_id, priority, created_at, rowid"
        ))?;
        let rows = stmt.query_map([agent_id], account_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn account(&self, id: &str) -> Result<Option<Account>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE id = ?1"),
                [id],
                account_from_row,
            )
            .optional()?)
    }

    /// Adds the account at the end of its agent's order. The first extra
    /// account of an agent also adds a `Default` account (labelled
    /// `default_label`) ahead of it, so the CLI's normal sign-in keeps taking
    /// part in the order.
    pub fn add_account(&mut self, new: NewAccount, default_label: &str) -> Result<Account> {
        let tx = self.conn.transaction()?;
        let has_default: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE agent_id = ?1 AND kind = 'default')",
            [&new.agent_id],
            |r| r.get(0),
        )?;
        if new.kind == AccountKind::Default && has_default {
            return Err(StoreError::DuplicateDefault(new.agent_id));
        }
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM accounts WHERE agent_id = ?1",
            [&new.agent_id],
            |r| r.get(0),
        )?;
        if count == 0 && new.kind != AccountKind::Default {
            insert_account(
                &tx,
                &NewAccount {
                    id: None,
                    agent_id: new.agent_id.clone(),
                    label: default_label.to_string(),
                    kind: AccountKind::Default,
                    profile_dir: None,
                    needs_login: false,
                },
            )?;
        }
        let id = insert_account(&tx, &new)?;
        tx.commit()?;
        self.account(&id)?.ok_or(StoreError::UnknownAccount(id))
    }

    pub fn rename_account(&self, id: &str, label: &str) -> Result<()> {
        self.update_account(id, "UPDATE accounts SET label = ?2 WHERE id = ?1", label)
    }

    /// Removes the account. Chats that last ran on it forget it; when it was
    /// a profile their native session lived in its folder, so that is
    /// forgotten too. Its key and folder are the caller's to clean up.
    pub fn remove_account(&mut self, id: &str) -> Result<Account> {
        let account = self.account(id)?.ok_or_else(|| StoreError::UnknownAccount(id.into()))?;
        let tx = self.conn.transaction()?;
        if account.kind == AccountKind::Profile {
            tx.execute(
                "UPDATE chats SET account_id = NULL, native_session_id = NULL WHERE account_id = ?1",
                [id],
            )?;
        } else {
            tx.execute("UPDATE chats SET account_id = NULL WHERE account_id = ?1", [id])?;
        }
        tx.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(account)
    }

    /// Puts the agent's accounts in the given order. Accounts left out keep
    /// their relative order after the listed ones; unknown ids are ignored.
    pub fn reorder_accounts(&mut self, agent_id: &str, ordered_ids: &[String]) -> Result<()> {
        let current = self.list_accounts(Some(agent_id))?;
        let mut order: Vec<&str> = ordered_ids
            .iter()
            .map(String::as_str)
            .filter(|id| current.iter().any(|a| a.id == *id))
            .collect();
        order.dedup();
        for account in &current {
            if !order.contains(&account.id.as_str()) {
                order.push(&account.id);
            }
        }
        let tx = self.conn.transaction()?;
        for (priority, id) in order.iter().enumerate() {
            tx.execute(
                "UPDATE accounts SET priority = ?1 WHERE id = ?2",
                params![priority as i64, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_account_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.update_account(id, "UPDATE accounts SET enabled = ?2 WHERE id = ?1", enabled)
    }

    /// Marks the account used up. `AuthExpired` sets `needs_login` (which
    /// time never clears); any other reason holds it until `until` (Unix s).
    pub fn mark_account_exhausted(
        &self,
        id: &str,
        reason: ExhaustedReason,
        until: Option<i64>,
    ) -> Result<()> {
        let changed = if reason == ExhaustedReason::AuthExpired {
            self.conn.execute(
                "UPDATE accounts SET needs_login = 1, exhausted_reason = ?2 WHERE id = ?1",
                params![id, reason.as_str()],
            )?
        } else {
            self.conn.execute(
                "UPDATE accounts SET exhausted_until = ?2, exhausted_reason = ?3 WHERE id = ?1",
                params![id, until, reason.as_str()],
            )?
        };
        if changed == 0 {
            return Err(StoreError::UnknownAccount(id.to_string()));
        }
        Ok(())
    }

    /// Clears the exhaustion and the sign-in flag: the account is usable again.
    pub fn clear_account_exhausted(&self, id: &str) -> Result<()> {
        self.update_account(
            id,
            "UPDATE accounts SET exhausted_until = NULL, exhausted_reason = NULL, needs_login = ?2
             WHERE id = ?1",
            false,
        )
    }

    /// Who the account is signed in as (`None` forgets it, e.g. on sign-out).
    pub fn set_account_identity(&self, id: &str, identity: Option<&AccountIdentity>) -> Result<()> {
        let empty = AccountIdentity::default();
        let identity = identity.unwrap_or(&empty);
        let changed = self.conn.execute(
            "UPDATE accounts SET email = ?2, org_id = ?3, org_name = ?4, plan = ?5 WHERE id = ?1",
            params![id, identity.email, identity.org_id, identity.org_name, identity.plan],
        )?;
        if changed == 0 {
            return Err(StoreError::UnknownAccount(id.to_string()));
        }
        Ok(())
    }

    pub fn set_account_needs_login(&self, id: &str, needs_login: bool) -> Result<()> {
        self.update_account(id, "UPDATE accounts SET needs_login = ?2 WHERE id = ?1", needs_login)
    }

    /// Records a turn on the account at `now_millis`, always later than any
    /// earlier use of any account, so the order of use is strict.
    pub fn touch_account(&self, id: &str, now_millis: i64) -> Result<()> {
        self.update_account(
            id,
            "UPDATE accounts SET last_used_at =
                MAX(?2, COALESCE((SELECT MAX(last_used_at) FROM accounts), 0) + 1)
             WHERE id = ?1",
            now_millis,
        )
    }

    /// The account the chat last ran on.
    pub fn chat_account_id(&self, chat_id: &str) -> Result<Option<String>> {
        let id = self
            .conn
            .query_row("SELECT account_id FROM chats WHERE id = ?1", [chat_id], |r| {
                r.get::<_, Option<String>>(0)
            })
            .optional()?;
        Ok(id.flatten())
    }

    pub fn chat_account_pinned(&self, chat_id: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT account_pinned FROM chats WHERE id=?1", [chat_id], |r| r.get(0))
            .optional()?
            .unwrap_or(false))
    }

    pub fn pin_chat_account(&self, chat_id: &str, account_id: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET account_id=?1, account_pinned=(?1 IS NOT NULL) WHERE id=?2",
            params![account_id, chat_id],
        )?;
        Ok(())
    }

    pub fn set_chat_account(&self, chat_id: &str, account_id: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET account_id = ?1, account_pinned = 0 WHERE id = ?2 AND (?1 IS NULL OR account_pinned = 0)",
            params![account_id, chat_id],
        )?;
        Ok(())
    }

    /// Whether a chat moves to another account by itself when its account runs out. Default on.
    pub fn auto_switch(&self) -> Result<bool> {
        Ok(self.get_setting(AUTO_SWITCH_KEY)?.is_none_or(|v| v != "false"))
    }

    pub fn set_auto_switch(&self, on: bool) -> Result<()> {
        self.set_setting(AUTO_SWITCH_KEY, if on { "true" } else { "false" })
    }

    /// Default `Priority`.
    pub fn switch_strategy(&self) -> Result<SwitchStrategy> {
        Ok(self.get_setting(STRATEGY_KEY)?.map(|v| SwitchStrategy::parse(&v)).unwrap_or_default())
    }

    pub fn set_switch_strategy(&self, strategy: SwitchStrategy) -> Result<()> {
        self.set_setting(STRATEGY_KEY, strategy.as_str())
    }

    fn update_account(&self, id: &str, sql: &str, value: impl rusqlite::ToSql) -> Result<()> {
        if self.conn.execute(sql, params![id, value])? == 0 {
            return Err(StoreError::UnknownAccount(id.to_string()));
        }
        Ok(())
    }
}

fn insert_account(tx: &rusqlite::Transaction<'_>, new: &NewAccount) -> Result<String> {
    let id = new.id.clone().unwrap_or_else(new_id);
    let profile_dir = match &new.profile_dir {
        Some(dir) => {
            Some(dir.to_str().ok_or_else(|| StoreError::NonUnicodePath(dir.clone()))?.to_string())
        }
        None => None,
    };
    let priority: i64 = tx.query_row(
        "SELECT COALESCE(MAX(priority) + 1, 0) FROM accounts WHERE agent_id = ?1",
        [&new.agent_id],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO accounts (id, agent_id, label, kind, profile_dir, priority, enabled, needs_login, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8)",
        params![
            id,
            new.agent_id,
            new.label,
            new.kind.as_str(),
            profile_dir,
            priority,
            new.needs_login,
            now_millis()
        ],
    )?;
    Ok(id)
}

fn account_from_row(row: &Row<'_>) -> rusqlite::Result<Account> {
    let kind: String = row.get(3)?;
    Ok(Account {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        label: row.get(2)?,
        // The CHECK constraint allows only known kinds.
        kind: AccountKind::parse(&kind).unwrap_or(AccountKind::Default),
        profile_dir: row.get::<_, Option<String>>(4)?.map(PathBuf::from),
        priority: row.get(5)?,
        enabled: row.get(6)?,
        exhausted_until: row.get(7)?,
        exhausted_reason: row.get::<_, Option<String>>(8)?.and_then(|r| ExhaustedReason::parse(&r)),
        needs_login: row.get(9)?,
        last_used_at: row.get(10)?,
        created_at: row.get(11)?,
        identity: {
            let identity = AccountIdentity {
                email: row.get(12)?,
                org_id: row.get(13)?,
                org_name: row.get(14)?,
                plan: row.get(15)?,
            };
            (identity != AccountIdentity::default()).then_some(identity)
        },
    })
}

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project { id: row.get(0)?, name: row.get(1)?, path: row.get(2)?, created_at: row.get(3)? })
}

fn chat_from_row(row: &Row<'_>) -> rusqlite::Result<Chat> {
    Ok(Chat {
        id: row.get(0)?,
        project_id: row.get(1)?,
        planet_name: row.get(2)?,
        title: row.get(3)?,
        agent_id: row.get(4)?,
        status: ChatStatus::parse(&row.get::<_, String>(5)?),
        pinned: row.get(6)?,
        archived: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        workspace: WorkspaceMode::parse(&row.get::<_, String>(10)?),
        branch: row.get(11)?,
        model: row.get(12)?,
        effort: row.get(13)?,
        mode: PermissionMode::parse(&row.get::<_, String>(14)?),
        parent_chat_id: row.get(15)?,
        origin: ChatOrigin::parse(&row.get::<_, String>(16)?),
    })
}

fn handoff_from_row(row: &Row<'_>) -> rusqlite::Result<Handoff> {
    let files: String = row.get(4)?;
    Ok(Handoff {
        id: row.get(0)?,
        from_chat_id: row.get(1)?,
        to_chat_id: row.get(2)?,
        brief_md: row.get(3)?,
        files: serde_json::from_str(&files).unwrap_or_default(),
        status: HandoffStatus::parse(&row.get::<_, String>(5)?),
        created_at: row.get(6)?,
    })
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn now_millis() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with_project() -> (Store, Project) {
        let store = Store::open_in_memory().unwrap();
        let project = store.add_project(r"D:\Projects\demo-app").unwrap();
        (store, project)
    }

    #[test]
    fn usage_limits_are_kept_per_account() {
        let store = Store::open_in_memory().unwrap();
        let window = |pct: f64| bhippi_protocol::LimitWindow {
            kind: "five_hour".into(),
            label: "5-hour limit".into(),
            used_pct: pct,
            resets_at: Some(100),
        };
        let snap = |agent: &str, plan: Option<&str>, windows| LimitsSnapshot {
            agent_id: agent.into(),
            plan: plan.map(Into::into),
            windows,
            updated_at_ms: 1,
        };
        assert_eq!(store.usage_limits("claude:default").unwrap(), None);
        store
            .set_usage_limits("claude:default", &snap("claude", Some("Team"), vec![window(3.0)]))
            .unwrap();
        store
            .set_usage_limits("acc-work", &snap("claude", Some("Max"), vec![window(70.0)]))
            .unwrap();
        // A later reading replaces the account's own, not the other's.
        store
            .set_usage_limits("claude:default", &snap("claude", Some("Team"), vec![window(5.0)]))
            .unwrap();
        assert_eq!(store.usage_limits("claude:default").unwrap().unwrap().windows[0].used_pct, 5.0);
        assert_eq!(store.usage_limits("acc-work").unwrap().unwrap().windows[0].used_pct, 70.0);
        // No windows: the plan changes, the last windows stay.
        store.set_usage_limits("acc-work", &snap("claude", Some("Pro"), Vec::new())).unwrap();
        let work = store.usage_limits("acc-work").unwrap().unwrap();
        assert_eq!((work.plan.as_deref(), work.windows.len()), (Some("Pro"), 1));
        // ... and nothing is kept for an account never read.
        store.set_usage_limits("codex:default", &snap("codex", None, Vec::new())).unwrap();
        assert_eq!(store.usage_limits("codex:default").unwrap(), None);
        let keys: Vec<String> =
            store.all_usage_limits().unwrap().into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["acc-work", "claude:default"]);
        // An unreadable reading counts as none.
        store.set_setting("usage-limits:broken", "{not json").unwrap();
        assert_eq!(store.usage_limits("broken").unwrap(), None);
        assert_eq!(store.all_usage_limits().unwrap().len(), 2);
    }

    #[test]
    fn project_name_comes_from_the_folder_and_adding_twice_is_idempotent() {
        let (store, project) = store_with_project();
        assert_eq!(project.name, "demo-app");
        let again = store.add_project(r"D:\Projects\demo-app").unwrap();
        assert_eq!(again.id, project.id);
        assert_eq!(store.list_projects().unwrap().len(), 1);
    }

    #[test]
    fn chats_get_planet_names_in_order_and_archiving_frees_a_name() {
        let (mut store, project) = store_with_project();
        let sun = store.create_chat(&project.id, "claude").unwrap();
        let mercury = store.create_chat(&project.id, "codex").unwrap();
        assert_eq!((sun.planet_name.as_str(), mercury.planet_name.as_str()), ("Sun", "Mercury"));

        store.archive_chat(&sun.id).unwrap();
        let next = store.create_chat(&project.id, "claude").unwrap();
        assert_eq!(next.planet_name, "Sun");

        let names: Vec<_> =
            store.list_chats().unwrap().into_iter().map(|c| c.planet_name).collect();
        assert_eq!(names, ["Mercury", "Sun"]);
    }

    #[test]
    fn a_reader_of_its_own_reads_while_the_store_is_in_use_and_never_writes() {
        let dir = std::env::temp_dir().join(format!("bhippi-store-reader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bhippi.db");
        let _ = std::fs::remove_file(&path);
        assert!(Store::open_to_read(&path).is_err(), "it makes no file");
        let store = Store::open(&path).unwrap();
        store.set_setting("k", "before").unwrap();
        let reader = Store::open_to_read(&path).unwrap();
        assert_eq!(reader.get_setting("k").unwrap().as_deref(), Some("before"));
        assert!(reader.set_setting("k", "changed").is_err());
        store.set_setting("k", "after").unwrap();
        assert_eq!(reader.get_setting("k").unwrap().as_deref(), Some("after"));
        let another = store.reader().expect("a store in a file has readers");
        assert_eq!(another.get_setting("k").unwrap().as_deref(), Some("after"));
        assert!(another.set_setting("k", "changed").is_err());
        assert!(Store::open_in_memory().unwrap().reader().is_none());
        drop((store, reader, another));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_user_texts_are_the_users_own_messages_oldest_first() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let user = |text: &str| AgentEvent::UserMessage {
            message_id: text.into(),
            text: text.into(),
            files: Vec::new(),
        };
        store.append_event(&chat.id, &user("first")).unwrap();
        store.append_event(&chat.id, &AgentEvent::Status { status: ChatStatus::Running }).unwrap();
        store.append_event(&chat.id, &user("second")).unwrap();
        store.append_event(&chat.id, &user("third")).unwrap();
        assert_eq!(store.recent_user_texts(10).unwrap(), ["first", "second", "third"]);
        assert_eq!(store.recent_user_texts(2).unwrap(), ["second", "third"]);
    }

    #[test]
    fn creating_a_chat_in_an_unknown_project_fails() {
        let mut store = Store::open_in_memory().unwrap();
        assert!(matches!(
            store.create_chat("nope", "claude"),
            Err(StoreError::UnknownProject(id)) if id == "nope"
        ));
    }

    #[test]
    fn removing_a_project_removes_its_chats_and_events() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        store.append_event(&chat.id, &AgentEvent::Status { status: ChatStatus::Running }).unwrap();

        store.remove_project(&project.id).unwrap();
        assert!(store.list_chats().unwrap().is_empty());
        assert!(store.list_events(&chat.id).unwrap().is_empty());
    }

    #[test]
    fn a_project_put_away_keeps_its_chats_and_comes_back_whole() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let put_away = store.create_chat(&project.id, "claude").unwrap();
        store.archive_chat(&put_away.id).unwrap();
        store.append_event(&chat.id, &said("u1")).unwrap();

        store.put_project_away(&project.id).unwrap();
        assert!(store.list_projects().unwrap().is_empty());
        assert!(store.list_chats().unwrap().is_empty());
        assert!(store.archived_chats().unwrap().is_empty());
        assert!(!store.is_hidden_project(&project.id).unwrap(), "not the Orchestrator's");
        assert_eq!(store.list_events(&chat.id).unwrap(), vec![said("u1")]);

        let back = store.add_project(&project.path).unwrap();
        assert_eq!(back.id, project.id);
        assert_eq!(store.list_chats().unwrap()[0].id, chat.id);
        assert_eq!(store.archived_chats().unwrap()[0].id, put_away.id);

        // The same folder, typed in other letter case.
        if cfg!(windows) {
            store.put_project_away(&project.id).unwrap();
            let back = store.add_project(&project.path.to_lowercase()).unwrap();
            assert_eq!((back.id, back.path), (project.id, project.path));
            assert_eq!(store.list_projects().unwrap().len(), 1);
        }
    }

    #[test]
    fn recent_events_are_the_newest_without_streamed_output() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap().id;
        for id in ["u1", "u2", "u3"] {
            store.append_event(&chat, &said(id)).unwrap();
            let output = AgentEvent::ToolUpdate { tool_call_id: "t".into(), output: id.into() };
            store.append_event(&chat, &output).unwrap();
        }
        assert_eq!(store.recent_events(&chat, 2).unwrap(), vec![said("u2"), said("u3")]);
        assert_eq!(store.recent_events(&chat, 9).unwrap().len(), 3);
    }

    fn said(id: &str) -> AgentEvent {
        AgentEvent::UserMessage { message_id: id.into(), text: id.into(), files: Vec::new() }
    }

    fn took_back(id: &str) -> AgentEvent {
        AgentEvent::ConversationRewound { message_id: id.into(), error: None }
    }

    #[test]
    fn a_chat_opens_at_its_last_clear_and_pages_back_to_its_first_message() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap().id;
        let other = store.create_chat(&project.id, "claude").unwrap().id;
        assert_eq!(store.conversation_start(&chat).unwrap(), 0);
        assert_eq!(store.earlier_start(&chat, 0, 2).unwrap(), None);
        // 1–4: four messages, 5: the clear, 6: what came after.
        for id in ["u1", "u2", "u3", "u4"] {
            store.append_event(&chat, &said(id)).unwrap();
        }
        store.append_event(&chat, &AgentEvent::ConversationCleared { erased: false }).unwrap();
        store.append_event(&chat, &said("u5")).unwrap();
        store.append_event(&other, &said("x")).unwrap();

        assert_eq!(store.conversation_start(&chat).unwrap(), 5);
        assert_eq!(store.conversation_start(&other).unwrap(), 0);
        let shown: Vec<_> =
            store.list_events_timed_from(&chat, 5).unwrap().into_iter().map(|(e, _)| e).collect();
        assert_eq!(shown, vec![AgentEvent::ConversationCleared { erased: false }, said("u5")]);

        // Two messages a page; the last page says there is no more.
        assert_eq!(store.earlier_start(&chat, 5, 2).unwrap(), Some((3, true)));
        assert_eq!(store.earlier_start(&chat, 3, 2).unwrap(), Some((0, false)));
        assert_eq!(store.earlier_start(&chat, 5, 9).unwrap(), Some((0, false)));
        assert_eq!(store.list_events_timed_from(&chat, 0).unwrap().len(), 6);
    }

    #[test]
    fn showing_a_chat_skips_tool_reports_that_later_ones_replaced() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap().id;
        let report =
            |n: usize| AgentEvent::ToolUpdate { tool_call_id: "t".into(), output: "x".repeat(n) };
        let end =
            AgentEvent::ToolEnd { tool_call_id: "t".into(), ok: true, output: Some("done".into()) };
        let mut log = vec![said("u1")];
        log.extend((1..=20).map(report));
        log.push(end.clone());
        log.push(report(1));
        store.append_events(&chat, &log).unwrap();

        let shown: Vec<_> =
            store.list_events_timed_from(&chat, 0).unwrap().into_iter().map(|(e, _)| e).collect();
        let mut want = vec![said("u1")];
        want.extend((17..=20).map(report));
        want.extend([end, report(1)]);
        assert_eq!(shown, want);
        assert_eq!(store.conversation_events(&chat).unwrap(), want);
        assert_eq!(store.events_before(&chat, 22).unwrap(), want[..5]);
        assert_eq!(store.list_events(&chat).unwrap().len(), log.len(), "all of it stays stored");
    }

    #[test]
    fn a_running_tool_keeps_only_its_newest_report() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap().id;
        let report = |call: &str, output: &str| AgentEvent::ToolUpdate {
            tool_call_id: call.into(),
            output: output.into(),
        };
        let in_task = |event| AgentEvent::TaskEvent {
            task_id: "k".into(),
            event: Box::new(event),
            at_ms: None,
        };
        let end = AgentEvent::ToolEnd { tool_call_id: "a".into(), ok: true, output: None };
        // Two tools side by side, and one of a task with the same call id.
        for event in [
            report("a", "1"),
            report("b", "1"),
            in_task(report("a", "t1")),
            report("a", "12"),
            in_task(report("a", "t12")),
            report("b", "12"),
        ] {
            store.append_event(&chat, &event).unwrap();
        }
        let last = store.append_event(&chat, &end).unwrap();
        assert_eq!(last, 7, "numbers are never given out twice");
        let kept = [report("a", "12"), in_task(report("a", "t12")), report("b", "12"), end];
        assert_eq!(store.list_events(&chat).unwrap(), kept);
        assert_eq!(store.events_after(&chat, 5).unwrap(), kept[2..]);
        // A call id used again after its end is a new report.
        store.append_event(&chat, &report("a", "new")).unwrap();
        assert_eq!(store.list_events(&chat).unwrap().len(), 5);
    }

    #[test]
    fn a_rewind_past_the_start_moves_the_start_back() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap().id;
        // u2 was taken back after the clear, and the clear with it: the
        // conversation goes on from u1.
        for event in [
            said("u1"),
            said("u2"),
            AgentEvent::ConversationCleared { erased: false },
            took_back("u2"),
            said("u3"),
        ] {
            store.append_event(&chat, &event).unwrap();
        }
        assert_eq!(store.conversation_start(&chat).unwrap(), 0);
        assert_eq!(store.earlier_start(&chat, 5, 1).unwrap(), Some((2, true)));
        // A refused rewind changes nothing.
        let other = store.create_chat(&project.id, "claude").unwrap().id;
        let refused =
            AgentEvent::ConversationRewound { message_id: "u1".into(), error: Some("no".into()) };
        for event in [said("u1"), AgentEvent::ConversationCleared { erased: false }, refused] {
            store.append_event(&other, &event).unwrap();
        }
        assert_eq!(store.conversation_start(&other).unwrap(), 2);
    }

    #[test]
    fn events_are_stored_in_order_per_chat() {
        let (mut store, project) = store_with_project();
        let a = store.create_chat(&project.id, "claude").unwrap();
        let b = store.create_chat(&project.id, "claude").unwrap();

        let first = AgentEvent::MessageDelta { message_id: "m1".into(), text: "Hel".into() };
        let second = AgentEvent::MessageDone { message_id: "m1".into(), text: "Hello".into() };
        assert_eq!(store.append_event(&a.id, &first).unwrap(), 1);
        assert_eq!(store.append_event(&b.id, &first).unwrap(), 1);
        assert_eq!(store.append_event(&a.id, &second).unwrap(), 2);

        assert_eq!(store.list_events(&a.id).unwrap(), vec![first.clone(), second]);
        assert_eq!(store.list_events(&b.id).unwrap(), vec![first]);
        let timed = store.list_events_timed(&a.id).unwrap();
        assert_eq!(timed.len(), 2);
        assert!(timed.iter().all(|(_, ts)| *ts > 1_600_000_000_000), "stored in Unix ms");
        assert!(timed[0].1 <= timed[1].1);
        assert_eq!(store.last_event_seq(&a.id).unwrap(), 2);
        assert_eq!(store.last_event_seq(&b.id).unwrap(), 1);
        assert_eq!(store.last_event_seq("no-such-chat").unwrap(), 0);

        let done: Vec<_> = store.events_since(0, &["message-done"]).unwrap();
        assert_eq!(
            done,
            vec![(
                a.id.clone(),
                AgentEvent::MessageDone { message_id: "m1".into(), text: "Hello".into() }
            )]
        );
        assert!(store.events_since(i64::MAX, &["message-done"]).unwrap().is_empty());
        assert!(store.events_since(0, &[]).unwrap().is_empty());
        assert_eq!(store.events_since(0, &["message-delta", "message-done"]).unwrap().len(), 3);
    }

    #[test]
    fn append_events_writes_a_batch_in_order() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let one = AgentEvent::UserMessage {
            message_id: "u1".into(),
            text: "hi".into(),
            files: Vec::new(),
        };
        store.append_event(&chat.id, &one).unwrap();
        let batch: Vec<AgentEvent> = (0..50)
            .map(|i| AgentEvent::MessageDone { message_id: format!("m{i}"), text: i.to_string() })
            .collect();
        assert_eq!(store.append_events(&chat.id, &batch).unwrap(), 51);
        let saved = store.list_events(&chat.id).unwrap();
        assert_eq!(saved.len(), 51);
        assert_eq!(saved[0], one);
        assert_eq!(saved[50], batch[49]);
        assert_eq!(store.append_events(&chat.id, &[]).unwrap(), 51);
    }

    #[test]
    fn chat_settings_persist_and_default_to_ask() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let fresh = store.list_chats().unwrap().remove(0);
        assert_eq!((fresh.model, fresh.effort, fresh.mode), (None, None, PermissionMode::Ask));

        store
            .set_chat_settings(&chat.id, "codex", Some("gpt-x"), Some("high"), PermissionMode::Plan)
            .unwrap();
        let saved = store.list_chats().unwrap().remove(0);
        assert_eq!(saved.agent_id, "codex");
        assert_eq!(saved.model.as_deref(), Some("gpt-x"));
        assert_eq!(saved.effort.as_deref(), Some("high"));
        assert_eq!(saved.mode, PermissionMode::Plan);

        store.set_chat_settings(&chat.id, "codex", None, None, PermissionMode::FullAuto).unwrap();
        let cleared = store.list_chats().unwrap().remove(0);
        assert_eq!(
            (cleared.model, cleared.effort, cleared.mode),
            (None, None, PermissionMode::FullAuto)
        );

        assert!(matches!(
            store.set_chat_settings("nope", "codex", None, None, PermissionMode::Ask),
            Err(StoreError::UnknownChat(_))
        ));
    }

    #[test]
    fn status_title_and_settings_persist() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        store.set_chat_status(&chat.id, ChatStatus::Waiting).unwrap();
        store.rename_chat(&chat.id, "Fix login").unwrap();

        let saved = store.list_chats().unwrap().remove(0);
        assert_eq!(saved.status, ChatStatus::Waiting);
        assert_eq!(saved.display_name(), "Fix login");

        assert_eq!(store.get_setting("theme").unwrap(), None);
        store.set_setting("theme", "dark").unwrap();
        store.set_setting("theme", "light").unwrap();
        assert_eq!(store.get_setting("theme").unwrap().as_deref(), Some("light"));
        store.delete_setting("theme").unwrap();
        assert_eq!(store.get_setting("theme").unwrap(), None);
        store.delete_setting("never-set").unwrap();
    }

    #[test]
    fn archived_chats_are_listed_newest_first() {
        let (mut store, project) = store_with_project();
        let kept = store.create_chat(&project.id, "claude").unwrap();
        let old = store.create_chat(&project.id, "claude").unwrap();
        assert!(store.archived_chats().unwrap().is_empty());
        store.archive_chat(&old.id).unwrap();
        let archived = store.archived_chats().unwrap();
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].id, old.id);
        assert!(archived[0].archived);
        assert!(store.list_chats().unwrap().iter().any(|c| c.id == kept.id));
    }

    #[test]
    fn unarchive_brings_a_chat_back_and_renames_on_a_clash() {
        let (mut store, project) = store_with_project();
        let sun = store.create_chat(&project.id, "claude").unwrap();
        store.archive_chat(&sun.id).unwrap();
        // "Sun" is free again, so the next chat takes it.
        let new_sun = store.create_chat(&project.id, "claude").unwrap();
        assert_eq!(new_sun.planet_name, sun.planet_name);
        let back = store.unarchive_chat(&sun.id).unwrap();
        assert!(!back.archived);
        assert_eq!(back.project_id, project.id);
        assert_ne!(back.planet_name, new_sun.planet_name);
        assert!(store.archived_chats().unwrap().is_empty());
        let listed: Vec<_> = store.chats_in_project(&project.id).unwrap();
        assert!(listed.iter().any(|c| c.id == sun.id));

        // No clash: the name is kept.
        let other = store.create_chat(&project.id, "claude").unwrap();
        store.archive_chat(&other.id).unwrap();
        assert_eq!(store.unarchive_chat(&other.id).unwrap().planet_name, other.planet_name);
        assert!(store.unarchive_chat("missing").is_err());
    }

    #[test]
    fn delete_chat_removes_the_chat_and_its_events() {
        let (mut store, project) = store_with_project();
        let parent = store.create_chat(&project.id, "claude").unwrap();
        let child = store.create_chat(&project.id, "claude").unwrap();
        store.set_chat_origin(&child.id, ChatOrigin::SubChat, Some(&parent.id)).unwrap();
        store
            .append_event(&parent.id, &AgentEvent::Status { status: ChatStatus::Running })
            .unwrap();
        store.archive_chat(&parent.id).unwrap();
        // Settings kept under the chat's id go with it; the rest stay.
        store.set_setting(&format!("chat-dirs:{}", parent.id), "D:/x").unwrap();
        store.set_setting(&format!("tools.used:{}", parent.id), "apps").unwrap();
        store.set_setting(&format!("tools.used:{}", child.id), "apps").unwrap();
        store.set_setting("theme", "dark").unwrap();
        store.delete_chat(&parent.id).unwrap();
        for gone in ["chat-dirs:", "tools.used:"] {
            assert_eq!(store.get_setting(&format!("{gone}{}", parent.id)).unwrap(), None);
        }
        assert!(store.get_setting(&format!("tools.used:{}", child.id)).unwrap().is_some());
        assert_eq!(store.get_setting("theme").unwrap().as_deref(), Some("dark"));
        assert!(store.chat(&parent.id).unwrap().is_none());
        assert!(store.archived_chats().unwrap().is_empty());
        assert!(store.list_events(&parent.id).unwrap().is_empty());
        let child = store.chat(&child.id).unwrap().unwrap();
        assert_eq!(child.parent_chat_id, None);
        assert!(store.delete_chat(&parent.id).is_err());
    }

    #[test]
    fn native_session_id_is_stored_and_stale_statuses_reset() {
        let (mut store, project) = store_with_project();
        let running = store.create_chat(&project.id, "claude").unwrap();
        let done = store.create_chat(&project.id, "claude").unwrap();

        assert_eq!(store.native_session_id(&running.id).unwrap(), None);
        store.set_native_session_id(&running.id, Some("sess-1")).unwrap();
        assert_eq!(store.native_session_id(&running.id).unwrap().as_deref(), Some("sess-1"));
        assert_eq!(store.native_session_id("no-such-chat").unwrap(), None);

        store.set_chat_status(&running.id, ChatStatus::Running).unwrap();
        store.set_chat_status(&done.id, ChatStatus::Done).unwrap();
        assert_eq!(store.reset_active_statuses().unwrap(), 1);

        let statuses: Vec<_> = store.list_chats().unwrap().into_iter().map(|c| c.status).collect();
        assert_eq!(statuses, [ChatStatus::Idle, ChatStatus::Done]);
    }

    #[test]
    fn a_turn_left_running_by_the_last_run_ends_in_the_log() {
        let (mut store, project) = store_with_project();
        let stale = store.create_chat(&project.id, "claude").unwrap();
        let ended = store.create_chat(&project.id, "claude").unwrap();
        let running = AgentEvent::Status { status: ChatStatus::Running };
        let idle = AgentEvent::Status { status: ChatStatus::Idle };
        store.append_event(&stale.id, &running).unwrap();
        store.append_event(&stale.id, &AgentEvent::TurnInterrupted).unwrap();
        store.append_event(&ended.id, &running).unwrap();
        store.append_event(&ended.id, &idle).unwrap();

        assert_eq!(store.end_stale_turns().unwrap(), vec![stale.id.clone()]);
        let last = store.list_events(&stale.id).unwrap().pop();
        assert_eq!(last, Some(idle));
        assert_eq!(store.list_events(&ended.id).unwrap().len(), 2);
        // Once is enough.
        assert!(store.end_stale_turns().unwrap().is_empty());
    }

    #[test]
    fn a_chat_records_its_worktree_and_lists_it() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        assert_eq!((chat.workspace, chat.branch.as_deref()), (WorkspaceMode::Shared, None));
        assert_eq!(
            store.chat_workspace(&chat.id).unwrap(),
            ChatWorkspace {
                mode: WorkspaceMode::Shared,
                worktree_path: None,
                branch: None,
                external: false
            }
        );

        let path = PathBuf::from(r"C:\wt\demo-app-1234\sun");
        store.set_chat_worktree(&chat.id, &path, "bhippi/sun").unwrap();
        let ws = store.chat_workspace(&chat.id).unwrap();
        assert_eq!(ws.mode, WorkspaceMode::Worktree);
        assert_eq!(ws.worktree_path.as_deref(), Some(path.as_path()));
        assert_eq!(ws.branch.as_deref(), Some("bhippi/sun"));
        let listed = store.list_chats().unwrap().remove(0);
        assert_eq!(listed.workspace, WorkspaceMode::Worktree);
        assert_eq!(listed.branch.as_deref(), Some("bhippi/sun"));

        store.clear_chat_worktree(&chat.id).unwrap();
        assert_eq!(store.chat_workspace(&chat.id).unwrap().mode, WorkspaceMode::Shared);
        assert_eq!(store.list_chats().unwrap()[0].branch, None);

        assert!(matches!(store.chat_workspace("nope"), Err(StoreError::UnknownChat(_))));
        assert!(matches!(
            store.set_chat_worktree("nope", &path, "b"),
            Err(StoreError::UnknownChat(_))
        ));

        // The user's own worktree is marked as such, and sharing keeps the mark.
        let mine = PathBuf::from(r"D:\Projects\X-feature");
        store.set_chat_external_worktree(&chat.id, &mine, "feature/x").unwrap();
        assert!(store.chat_workspace(&chat.id).unwrap().external);
        let other = store.create_chat(&project.id, "claude").unwrap();
        store.share_workspace(&other.id, &chat.id).unwrap();
        assert!(store.chat_workspace(&other.id).unwrap().external);
        let together = store.chats_in_worktree(Path::new(r"d:\projects\x-feature"), &chat.id);
        let ids: Vec<String> = together.unwrap().into_iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![other.id.clone()]);
        assert_eq!(store.recorded_worktrees().unwrap(), [(mine, true)]);
        store.clear_chat_worktree(&chat.id).unwrap();
        assert!(!store.chat_workspace(&chat.id).unwrap().external);
    }

    #[test]
    fn active_chats_are_counted_per_project() {
        let (mut store, project) = store_with_project();
        let other = store.add_project(r"D:\Projects\other").unwrap();
        assert_eq!(store.count_active_chats_in_project(&project.id).unwrap(), 0);
        let a = store.create_chat(&project.id, "claude").unwrap();
        store.create_chat(&project.id, "claude").unwrap();
        store.create_chat(&other.id, "claude").unwrap();
        assert_eq!(store.count_active_chats_in_project(&project.id).unwrap(), 2);
        store.archive_chat(&a.id).unwrap();
        assert_eq!(store.count_active_chats_in_project(&project.id).unwrap(), 1);
        assert_eq!(store.count_active_chats_in_project(&other.id).unwrap(), 1);
    }

    fn new_account(agent: &str, label: &str, kind: AccountKind) -> NewAccount {
        NewAccount {
            id: None,
            agent_id: agent.into(),
            label: label.into(),
            kind,
            profile_dir: (kind == AccountKind::Profile)
                .then(|| PathBuf::from(format!(r"C:\profiles\{agent}\{label}"))),
            needs_login: kind == AccountKind::Profile,
        }
    }

    #[test]
    fn migration_3_adds_accounts_to_an_existing_database() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (index, sql) in MIGRATIONS[..2].iter().enumerate() {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", index + 1).unwrap();
            tx.commit().unwrap();
        }
        conn.execute(
            "INSERT INTO projects (id, name, path, created_at) VALUES ('p', 'demo', 'D:\\demo', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chats (id, project_id, planet_name, agent_id, created_at, updated_at)
             VALUES ('c', 'p', 'Sun', 'claude', 0, 0)",
            [],
        )
        .unwrap();

        let store = Store::init(conn).unwrap();
        let version: usize = store.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len());
        assert!(store.list_accounts(None).unwrap().is_empty());
        assert_eq!(store.list_chats().unwrap()[0].planet_name, "Sun");
        assert_eq!(store.chat_account_id("c").unwrap(), None);
        // Defaults for the switching settings.
        assert!(store.auto_switch().unwrap());
        assert_eq!(store.switch_strategy().unwrap(), SwitchStrategy::Priority);
    }

    #[test]
    fn the_first_extra_account_brings_a_default_one_and_order_is_kept() {
        let mut store = Store::open_in_memory().unwrap();
        let work = store
            .add_account(new_account("claude", "Work", AccountKind::Profile), "Default")
            .unwrap();
        let listed = store.list_accounts(Some("claude")).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!((listed[0].kind, listed[0].label.as_str()), (AccountKind::Default, "Default"));
        assert_eq!(listed[1], work);
        assert_eq!(work.priority, 1);
        assert!(work.needs_login);
        assert!(work.enabled);
        assert_eq!(work.profile_dir.as_deref(), Some(Path::new(r"C:\profiles\claude\Work")));

        let key = store
            .add_account(new_account("claude", "Key", AccountKind::ApiKey), "Default")
            .unwrap();
        assert_eq!(key.priority, 2);
        assert_eq!(store.list_accounts(Some("claude")).unwrap().len(), 3);
        // Other agents are untouched, and only one default per agent.
        assert!(store.list_accounts(Some("codex")).unwrap().is_empty());
        assert!(matches!(
            store.add_account(new_account("claude", "Again", AccountKind::Default), "Default"),
            Err(StoreError::DuplicateDefault(_))
        ));

        let default_id = listed[0].id.clone();
        store.reorder_accounts("claude", &[key.id.clone(), work.id.clone()]).unwrap();
        let order: Vec<_> =
            store.list_accounts(Some("claude")).unwrap().into_iter().map(|a| a.id).collect();
        assert_eq!(order, [key.id.clone(), work.id.clone(), default_id.clone()]);

        store.rename_account(&work.id, "Office").unwrap();
        store.set_account_enabled(&key.id, false).unwrap();
        let key_now = store.account(&key.id).unwrap().unwrap();
        assert!(!key_now.enabled);
        assert!(!key_now.is_usable(0));
        assert_eq!(store.account(&work.id).unwrap().unwrap().label, "Office");
        assert!(matches!(store.rename_account("nope", "x"), Err(StoreError::UnknownAccount(_))));
    }

    #[test]
    fn exhaustion_needs_login_use_and_removal() {
        let (mut store, project) = store_with_project();
        let a =
            store.add_account(new_account("codex", "A", AccountKind::Profile), "Default").unwrap();
        let b =
            store.add_account(new_account("codex", "B", AccountKind::ApiKey), "Default").unwrap();

        store.mark_account_exhausted(&b.id, ExhaustedReason::UsageLimit, Some(100)).unwrap();
        let b_now = store.account(&b.id).unwrap().unwrap();
        assert_eq!(b_now.exhausted_until, Some(100));
        assert_eq!(b_now.exhausted_reason, Some(ExhaustedReason::UsageLimit));
        assert!(!b_now.is_usable(99));
        assert!(b_now.is_usable(100), "usable again once the reset time passes");

        // An expired sign-in is not cleared by time.
        store.mark_account_exhausted(&a.id, ExhaustedReason::AuthExpired, Some(5)).unwrap();
        let a_now = store.account(&a.id).unwrap().unwrap();
        assert!(a_now.needs_login);
        assert_eq!(a_now.exhausted_until, None);
        assert!(!a_now.is_usable(i64::MAX - 1));
        store.clear_account_exhausted(&a.id).unwrap();
        store.clear_account_exhausted(&b.id).unwrap();
        assert!(store.account(&a.id).unwrap().unwrap().is_usable(0));
        assert_eq!(store.account(&b.id).unwrap().unwrap().exhausted_until, None);

        // Who it is signed in as is kept, and forgotten on sign-out.
        assert_eq!(store.account(&a.id).unwrap().unwrap().identity, None);
        let identity = AccountIdentity {
            email: Some("a@example.com".into()),
            org_id: Some("org-1".into()),
            org_name: None,
            plan: Some("Max".into()),
        };
        store.set_account_identity(&a.id, Some(&identity)).unwrap();
        assert_eq!(store.account(&a.id).unwrap().unwrap().identity, Some(identity.clone()));
        store.set_account_identity(&b.id, Some(&identity)).unwrap();
        store.set_account_identity(&b.id, None).unwrap();
        assert_eq!(store.account(&b.id).unwrap().unwrap().identity, None);
        assert!(matches!(
            store.set_account_identity("nope", None),
            Err(StoreError::UnknownAccount(_))
        ));

        store.touch_account(&a.id, 50).unwrap();
        store.touch_account(&b.id, 50).unwrap();
        let (ta, tb) = (
            store.account(&a.id).unwrap().unwrap().last_used_at.unwrap(),
            store.account(&b.id).unwrap().unwrap().last_used_at.unwrap(),
        );
        assert!(tb > ta, "uses are strictly ordered even within one millisecond");

        let chat = store.create_chat(&project.id, "codex").unwrap();
        store.set_chat_account(&chat.id, Some(&a.id)).unwrap();
        store.set_native_session_id(&chat.id, Some("thread-1")).unwrap();
        assert_eq!(store.chat_account_id(&chat.id).unwrap().as_deref(), Some(a.id.as_str()));
        // Removing a profile forgets the chat's session that lived in its folder.
        let removed = store.remove_account(&a.id).unwrap();
        assert_eq!(removed.id, a.id);
        assert_eq!(store.chat_account_id(&chat.id).unwrap(), None);
        assert_eq!(store.native_session_id(&chat.id).unwrap(), None);
        assert_eq!(store.list_accounts(Some("codex")).unwrap().len(), 2);
        assert!(matches!(store.remove_account(&a.id), Err(StoreError::UnknownAccount(_))));
    }

    #[test]
    fn switching_settings_persist_and_events_before_a_seq() {
        let (mut store, project) = store_with_project();
        store.set_auto_switch(false).unwrap();
        store.set_switch_strategy(SwitchStrategy::LeastRecentlyUsed).unwrap();
        assert!(!store.auto_switch().unwrap());
        assert_eq!(store.switch_strategy().unwrap(), SwitchStrategy::LeastRecentlyUsed);

        let chat = store.create_chat(&project.id, "claude").unwrap();
        for text in ["a", "b", "c"] {
            store
                .append_event(
                    &chat.id,
                    &AgentEvent::UserMessage {
                        message_id: text.into(),
                        text: text.into(),
                        files: Vec::new(),
                    },
                )
                .unwrap();
        }
        let before: Vec<_> = store.events_before(&chat.id, 3).unwrap();
        assert_eq!(before.len(), 2);
    }

    #[test]
    fn data_survives_reopening_the_file() {
        let dir = std::env::temp_dir().join(format!("bhippi-store-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("bhippi.db");
        {
            let mut store = Store::open(&file).unwrap();
            let project = store.add_project(r"D:\Projects\demo-app").unwrap();
            store.create_chat(&project.id, "claude").unwrap();
        }
        {
            let store = Store::open(&file).unwrap();
            assert_eq!(store.list_projects().unwrap().len(), 1);
            assert_eq!(store.list_chats().unwrap()[0].planet_name, "Sun");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migration_4_adds_handoffs_origins_and_hidden_projects() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (index, sql) in MIGRATIONS[..3].iter().enumerate() {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", index + 1).unwrap();
            tx.commit().unwrap();
        }
        conn.execute(
            "INSERT INTO projects (id, name, path, created_at) VALUES ('p', 'demo', 'D:/demo', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chats (id, project_id, planet_name, agent_id, created_at, updated_at)
             VALUES ('c', 'p', 'Sun', 'claude', 0, 0)",
            [],
        )
        .unwrap();

        let store = Store::init(conn).unwrap();
        let version: usize = store.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len());
        // Old rows keep working: a user chat in a visible project, no handoffs.
        let chat = &store.list_chats().unwrap()[0];
        assert_eq!((chat.origin, chat.parent_chat_id.as_deref()), (ChatOrigin::User, None));
        assert_eq!(store.list_projects().unwrap().len(), 1);
        assert!(store.handoffs_for_chat("c").unwrap().is_empty());
    }

    #[test]
    fn widget_edits_are_scoped_and_reject_stale_revisions() {
        use bhippi_protocol::widgets::WidgetCommand;
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let mut timer = Widget::timer("Swim");
        assert!(store.save_widget(&chat.id, "swim", 0, &timer).unwrap());
        assert!(!store.save_widget(&chat.id, "swim", 0, &timer).unwrap(), "duplicate create");
        timer.apply(&WidgetCommand::Start, 100).unwrap();
        assert!(store.save_widget(&chat.id, "swim", 1, &timer).unwrap());
        assert!(!store.save_widget(&chat.id, "swim", 1, &timer).unwrap(), "stale revision");
        assert_eq!(store.widget(&chat.id, "swim").unwrap(), Some((2, timer.clone())));
        assert!(store.widget("another", "swim").unwrap().is_none());
        let list = store.widgets(&chat.id).unwrap();
        assert_eq!(list, vec![("swim".to_string(), 2, timer)]);
        // Deleting the chat deletes its widgets.
        store.delete_chat(&chat.id).unwrap();
        assert!(store.widgets(&chat.id).unwrap().is_empty());
    }

    #[test]
    fn handoffs_round_trip_and_follow_their_chats() {
        let (mut store, project) = store_with_project();
        let from = store.create_chat(&project.id, "claude").unwrap();
        let to = store.create_chat(&project.id, "codex").unwrap();
        store.set_chat_origin(&to.id, ChatOrigin::Handoff, Some(&from.id)).unwrap();
        let handoff = store
            .add_handoff(NewHandoff {
                from_chat_id: from.id.clone(),
                to_chat_id: to.id.clone(),
                brief_md: "## Goal\nShip it".into(),
                files: vec!["src/main.rs".into(), "README.md".into()],
            })
            .unwrap();
        assert_eq!(handoff.status, HandoffStatus::Sent);
        assert_eq!(store.handoff(&handoff.id).unwrap().as_ref(), Some(&handoff));
        assert_eq!(store.handoffs_for_chat(&from.id).unwrap(), std::slice::from_ref(&handoff));
        assert_eq!(store.handoffs_for_chat(&to.id).unwrap(), std::slice::from_ref(&handoff));
        store.set_handoff_status(&handoff.id, HandoffStatus::Done).unwrap();
        assert_eq!(store.handoff(&handoff.id).unwrap().unwrap().status, HandoffStatus::Done);

        let reread = store.chat(&to.id).unwrap().unwrap();
        assert_eq!(reread.origin, ChatOrigin::Handoff);
        assert_eq!(reread.parent_chat_id.as_deref(), Some(from.id.as_str()));
        assert_eq!(store.count_children(&from.id, ChatOrigin::Handoff).unwrap(), 1);
        assert_eq!(store.count_children(&from.id, ChatOrigin::Orchestrator).unwrap(), 0);

        // Removing the project removes its chats; the handoff row stays, unlinked.
        store.remove_project(&project.id).unwrap();
        let orphan = store.handoff(&handoff.id).unwrap().unwrap();
        assert_eq!((orphan.from_chat_id, orphan.to_chat_id), (None, None));
    }

    #[test]
    fn hidden_projects_and_their_chats_stay_out_of_lists() {
        let (mut store, project) = store_with_project();
        let hidden = store.hidden_project(r"C:\data\orchestrator", "Orchestrator").unwrap();
        assert_eq!(store.hidden_project(r"C:\data\orchestrator", "x").unwrap(), hidden);
        assert_eq!(store.list_projects().unwrap(), std::slice::from_ref(&project));
        assert_eq!(store.project(&hidden.id).unwrap().as_ref(), Some(&hidden));
        let lead = store.create_chat(&hidden.id, "claude").unwrap();
        let user = store.create_chat(&project.id, "claude").unwrap();
        assert_eq!(store.list_chats().unwrap(), std::slice::from_ref(&user));
        assert_eq!(store.chats_in_project(&hidden.id).unwrap(), std::slice::from_ref(&lead));
        assert_eq!(store.chat(&lead.id).unwrap().map(|c| c.planet_name), Some(lead.planet_name));
        // The folder is taken: it cannot also be added as a user project.
        assert!(store.add_project(r"C:\data\orchestrator").is_err());
    }

    #[test]
    fn a_chat_can_share_another_chats_worktree() {
        let (mut store, project) = store_with_project();
        let a = store.create_chat(&project.id, "claude").unwrap();
        let b = store.create_chat(&project.id, "claude").unwrap();
        store.set_chat_worktree(&a.id, Path::new(r"C:\wt\sun"), "bhippi/sun").unwrap();
        store.share_workspace(&b.id, &a.id).unwrap();
        let workspace = store.chat_workspace(&b.id).unwrap();
        assert_eq!(workspace.mode, WorkspaceMode::Worktree);
        assert_eq!(workspace.branch.as_deref(), Some("bhippi/sun"));
        let c = store.create_chat(&project.id, "claude").unwrap();
        store.share_workspace(&a.id, &c.id).unwrap();
        assert_eq!(store.chat_workspace(&a.id).unwrap().mode, WorkspaceMode::Shared);
    }

    #[test]
    fn migration_6_adds_result_states_and_avatars_to_old_rows() {
        let mut conn = Connection::open_in_memory().unwrap();
        for (index, sql) in MIGRATIONS[..5].iter().enumerate() {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", index + 1).unwrap();
            tx.commit().unwrap();
        }
        conn.execute(
            "INSERT INTO projects (id, name, path, created_at) VALUES ('p', 'demo', 'D:/demo', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chats (id, project_id, planet_name, agent_id, created_at, updated_at)
             VALUES ('c', 'p', 'Sun', 'claude', 0, 0)",
            [],
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        let version: usize = store.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len());
        assert_eq!(store.result_state("c").unwrap(), None);
        assert_eq!(store.project_avatar("p").unwrap(), None);
        assert!(store.project_avatars().unwrap().is_empty());
        assert!(store.subchats("c").unwrap().is_empty());
        let links = store.chat_links().unwrap();
        assert_eq!(links[0].origin, ChatOrigin::User);
        assert_eq!(links[0].parent_chat_id, None);
    }

    #[test]
    fn sub_chats_and_their_result_states() {
        let (mut store, project) = store_with_project();
        let parent = store.create_chat(&project.id, "claude").unwrap();
        let by_agent = store.create_chat(&project.id, "claude").unwrap();
        let by_user = store.create_chat(&project.id, "claude").unwrap();
        let handoff = store.create_chat(&project.id, "claude").unwrap();
        store.set_chat_origin(&by_agent.id, ChatOrigin::SubChat, Some(&parent.id)).unwrap();
        store.set_chat_origin(&by_user.id, ChatOrigin::SubChatUser, Some(&parent.id)).unwrap();
        store.set_chat_origin(&handoff.id, ChatOrigin::Handoff, Some(&parent.id)).unwrap();
        let subs: Vec<String> =
            store.subchats(&parent.id).unwrap().into_iter().map(|c| c.id).collect();
        assert_eq!(subs, [by_agent.id.clone(), by_user.id.clone()]);
        assert_eq!(store.list_chats().unwrap()[1].origin, ChatOrigin::SubChat);

        store.set_result_state(&by_agent.id, Some(ResultState::Pending)).unwrap();
        assert_eq!(store.result_state(&by_agent.id).unwrap(), Some(ResultState::Pending));
        assert_eq!(
            store.subchats_in_state(&parent.id, ResultState::Pending).unwrap(),
            std::slice::from_ref(&by_agent.id)
        );
        store.set_result_state(&by_agent.id, Some(ResultState::Delivered)).unwrap();
        assert!(store.subchats_in_state(&parent.id, ResultState::Pending).unwrap().is_empty());
        for state in [ResultState::Pending, ResultState::Collected, ResultState::Delivered] {
            assert_eq!(ResultState::parse(state.as_str()), Some(state));
        }
        assert_eq!(ResultState::parse("?"), None);

        // Archiving the parent leaves the sub-chats with their link.
        store.archive_chat(&parent.id).unwrap();
        let links = store.chat_links().unwrap();
        assert!(links.iter().any(|l| l.id == parent.id && l.archived));
        assert!(
            links
                .iter()
                .any(|l| l.id == by_user.id && l.parent_chat_id.as_ref() == Some(&parent.id))
        );
    }

    #[test]
    fn late_usage_is_charged_to_the_originating_session() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let usage = AgentEvent::Usage {
            input_tokens: Some(300),
            output_tokens: None,
            cache_tokens: None,
            cost_usd: None,
            context_used: None,
            context_limit: None,
        };
        store.append_event(&chat.id, &usage).unwrap();
        let hit =
            AgentEvent::AccountExhausted { reason: ExhaustedReason::UsageLimit, resets_at: None };
        store.append_event(&chat.id, &hit).unwrap();
        store.set_chat_account(&chat.id, Some("later")).unwrap();
        store.append_from(&chat.id, &usage, Some(("codex", None, Some("original")))).unwrap();
        let reports = store.usage_since(0).unwrap();
        assert_eq!(reports[1].account_id.as_deref(), Some("original"));
        assert_eq!(reports[1].agent_id, "codex");
        assert_eq!(reports[0].account_id, None);
        assert_eq!(store.limit_hits_since(0).unwrap()[0].account_id, None);
        store.append_from(&chat.id, &hit, Some(("codex", None, Some("original")))).unwrap();
        assert_eq!(store.limit_hits_since(0).unwrap()[1].account_id.as_deref(), Some("original"));
    }

    #[test]
    fn usage_reports_are_read_back_with_their_chat() {
        let (mut store, project) = store_with_project();
        let chat = store.create_chat(&project.id, "claude").unwrap();
        let usage = |input: Option<u64>, cost: Option<f64>| AgentEvent::Usage {
            input_tokens: input,
            output_tokens: input.map(|i| i / 10),
            cache_tokens: None,
            cost_usd: cost,
            context_used: Some(5),
            context_limit: Some(100),
        };
        store.append_event(&chat.id, &usage(Some(1000), Some(0.5))).unwrap();
        // A context reading alone is not a usage report.
        store.append_event(&chat.id, &usage(None, None)).unwrap();
        store.append_event(&chat.id, &AgentEvent::Status { status: ChatStatus::Idle }).unwrap();
        store.append_event(&chat.id, &usage(Some(200), None)).unwrap();
        store
            .append_event(
                &chat.id,
                &AgentEvent::AccountExhausted {
                    reason: ExhaustedReason::UsageLimit,
                    resets_at: None,
                },
            )
            .unwrap();
        // The first report is old.
        store
            .conn
            .execute("UPDATE events SET ts = 1000 WHERE chat_id = ?1 AND seq = 1", [&chat.id])
            .unwrap();

        let all = store.usage_since(0).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].ts, 1000);
        assert_eq!(
            (all[0].input_tokens, all[0].output_tokens, all[0].cache_tokens),
            (1000, 100, 0)
        );
        assert_eq!(all[0].cost_usd, Some(0.5));
        assert_eq!(all[0].agent_id, "claude");
        assert_eq!(all[0].project_id, project.id);
        assert_eq!(all[1].input_tokens, 200);
        let recent = store.usage_since(2000).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].input_tokens, 200);
        let hits = store.limit_hits_since(0).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].agent_id, "claude");
    }

    #[test]
    fn project_avatars_are_saved_and_cleared() {
        let (store, project) = store_with_project();
        store.set_project_avatar(&project.id, Some("builtin:7")).unwrap();
        assert_eq!(store.project_avatar(&project.id).unwrap().as_deref(), Some("builtin:7"));
        assert_eq!(store.project_avatars().unwrap(), [(project.id.clone(), "builtin:7".into())]);
        store.set_project_avatar(&project.id, None).unwrap();
        assert_eq!(store.project_avatar(&project.id).unwrap(), None);
        assert!(matches!(
            store.set_project_avatar("nope", Some("builtin:1")),
            Err(StoreError::UnknownProject(_))
        ));
    }
}
