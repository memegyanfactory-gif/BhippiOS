//! SQLite persistence. One [`Store`] owns the connection; the core runtime is
//! its only writer.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use bhippi_protocol::{AgentEvent, Chat, ChatStatus, Project, next_planet_name};
use rusqlite::{Connection, OptionalExtension, Row, params};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("could not encode event: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("unknown project: {0}")]
    UnknownProject(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Each entry runs once, in order. `PRAGMA user_version` records how many have run.
const MIGRATIONS: &[&str] = &["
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
"];

const CHAT_COLUMNS: &str = "id, project_id, planet_name, title, agent_id, status, pinned, archived, created_at, updated_at";

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mut store = Self { conn };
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
            "SELECT id, name, path, created_at FROM projects ORDER BY created_at, rowid",
        )?;
        let rows = stmt.query_map([], project_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Adding a folder that is already a project returns the existing one.
    pub fn add_project(&self, path: &str) -> Result<Project> {
        let existing = self
            .conn
            .query_row(
                "SELECT id, name, path, created_at FROM projects WHERE path = ?1",
                [path],
                project_from_row,
            )
            .optional()?;
        if let Some(project) = existing {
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

    /// Removes the project and, by cascade, its chats and their events. Files on disk are untouched.
    pub fn remove_project(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM projects WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Chats that are not archived, oldest first.
    pub fn list_chats(&self) -> Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS} FROM chats WHERE archived = 0 ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([], chat_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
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
            status: ChatStatus::Idle,
            pinned: false,
            archived: false,
            created_at: now,
            updated_at: now,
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

    /// Archiving frees the chat's planet name for reuse.
    pub fn archive_chat(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE chats SET archived = 1, updated_at = ?1 WHERE id = ?2",
            params![now_millis(), id],
        )?;
        Ok(())
    }

    /// Appends to the chat's event log and returns the event's sequence number.
    pub fn append_event(&mut self, chat_id: &str, event: &AgentEvent) -> Result<i64> {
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
        tx.commit()?;
        Ok(seq)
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

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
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
}
