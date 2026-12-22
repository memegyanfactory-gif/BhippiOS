//! The brain's storage: what Bhippi remembers about the user, one row per
//! memory. Local only (this PC's database); the rules for what is kept and
//! how it is used live in `bhippi_core::brain`.

use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store, new_id, now_millis};

/// What a memory is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryKind {
    /// Who the user is: their name, how to address them.
    Person,
    /// How they like things done.
    Preference,
    /// One of their projects: what it is, where it stands.
    Project,
    /// Anything else worth knowing.
    Fact,
    /// Something that happened: a chat finished, a handoff.
    Activity,
    /// Older activity folded into one entry.
    Digest,
}

impl MemoryKind {
    pub const ALL: [Self; 6] =
        [Self::Person, Self::Preference, Self::Project, Self::Fact, Self::Activity, Self::Digest];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Preference => "preference",
            Self::Project => "project",
            Self::Fact => "fact",
            Self::Activity => "activity",
            Self::Digest => "digest",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Activity and digests: written by Bhippi from what happened.
    pub const fn is_history(self) -> bool {
        matches!(self, Self::Activity | Self::Digest)
    }
}

/// Where a memory came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemorySource {
    /// Learned from a conversation with the Orchestrator.
    Learned,
    /// Written or changed by the user (Settings › Memory).
    User,
    /// Recorded by Bhippi from what happened (activity, digests).
    Auto,
}

impl MemorySource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Learned => "learned",
            Self::User => "user",
            Self::Auto => "auto",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Learned, Self::User, Self::Auto].into_iter().find(|k| k.as_str() == s)
    }
}

/// One memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    pub id: String,
    pub kind: MemoryKind,
    pub text: String,
    pub source: MemorySource,
    /// The project it is about, when one.
    pub project_id: Option<String>,
    /// Unix milliseconds.
    pub created_at: i64,
    pub updated_at: i64,
}

const COLUMNS: &str = "id, kind, text, source, project_id, created_at, updated_at";

fn memory_from_row(row: &Row) -> rusqlite::Result<Memory> {
    let kind: String = row.get(1)?;
    let source: String = row.get(3)?;
    Ok(Memory {
        id: row.get(0)?,
        kind: MemoryKind::parse(&kind).unwrap_or(MemoryKind::Fact),
        text: row.get(2)?,
        source: MemorySource::parse(&source).unwrap_or(MemorySource::Learned),
        project_id: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

impl Store {
    /// Every memory, most recently changed first.
    pub fn list_memories(&self) -> Result<Vec<Memory>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM memories ORDER BY updated_at DESC, rowid DESC"
        ))?;
        let rows = stmt.query_map([], memory_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The memories of one kind, most recently changed first.
    pub fn memories_of_kind(&self, kind: MemoryKind) -> Result<Vec<Memory>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM memories WHERE kind = ?1 ORDER BY updated_at DESC, rowid DESC"
        ))?;
        let rows = stmt.query_map([kind.as_str()], memory_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn memory(&self, id: &str) -> Result<Option<Memory>> {
        Ok(self
            .conn
            .query_row(&format!("SELECT {COLUMNS} FROM memories WHERE id = ?1"), [id], |r| {
                memory_from_row(r)
            })
            .optional()?)
    }

    /// Keeps a new memory, dated now.
    pub fn add_memory(
        &self,
        kind: MemoryKind,
        text: &str,
        source: MemorySource,
        project_id: Option<&str>,
    ) -> Result<Memory> {
        self.add_memory_at(kind, text, source, project_id, now_millis())
    }

    /// Keeps a new memory dated `at` (Unix milliseconds).
    pub fn add_memory_at(
        &self,
        kind: MemoryKind,
        text: &str,
        source: MemorySource,
        project_id: Option<&str>,
        at: i64,
    ) -> Result<Memory> {
        let memory = Memory {
            id: new_id(),
            kind,
            text: text.to_string(),
            source,
            project_id: project_id.map(str::to_owned),
            created_at: at,
            updated_at: at,
        };
        self.conn.execute(
            &format!("INSERT INTO memories ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"),
            params![
                memory.id,
                kind.as_str(),
                memory.text,
                source.as_str(),
                memory.project_id,
                at,
                at
            ],
        )?;
        Ok(memory)
    }

    /// Changes a memory's text (and who wrote it), dated now. False when
    /// there is no such memory.
    pub fn update_memory(&self, id: &str, text: &str, source: MemorySource) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE memories SET text = ?2, source = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, text, source.as_str(), now_millis()],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_memory(&self, id: &str) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM memories WHERE id = ?1", [id])? > 0)
    }

    /// Removes several memories at once (folding activity into a digest).
    pub fn delete_memories(&mut self, ids: &[String]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut removed = 0;
        for id in ids {
            removed += tx.execute("DELETE FROM memories WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(removed)
    }

    /// Forgets everything. Returns how many memories there were.
    pub fn clear_memories(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM memories", [])?)
    }

    pub fn count_memories(&self, kind: MemoryKind) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM memories WHERE kind = ?1",
            [kind.as_str()],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(n).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memories_are_kept_changed_and_forgotten() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.list_memories().unwrap().is_empty());
        let name = store
            .add_memory_at(MemoryKind::Person, "Goes by Sam", MemorySource::Learned, None, 10)
            .unwrap();
        let pref = store
            .add_memory_at(
                MemoryKind::Preference,
                "Likes short answers",
                MemorySource::User,
                Some("p1"),
                20,
            )
            .unwrap();
        let all = store.list_memories().unwrap();
        assert_eq!(all, vec![pref.clone(), name.clone()], "newest first");
        assert_eq!(store.memory(&name.id).unwrap().as_ref(), Some(&name));
        assert_eq!(store.memories_of_kind(MemoryKind::Person).unwrap(), vec![name.clone()]);
        assert_eq!(store.count_memories(MemoryKind::Preference).unwrap(), 1);

        assert!(store.update_memory(&name.id, "Goes by Sammy", MemorySource::User).unwrap());
        let changed = store.memory(&name.id).unwrap().unwrap();
        assert_eq!((changed.text.as_str(), changed.source), ("Goes by Sammy", MemorySource::User));
        assert!(changed.updated_at > 10 && changed.created_at == 10);
        assert!(!store.update_memory("nope", "x", MemorySource::User).unwrap());

        assert!(store.delete_memory(&pref.id).unwrap());
        assert!(!store.delete_memory(&pref.id).unwrap());
        assert_eq!(store.clear_memories().unwrap(), 1);
        assert!(store.list_memories().unwrap().is_empty());
    }

    #[test]
    fn several_memories_go_at_once() {
        let mut store = Store::open_in_memory().unwrap();
        let ids: Vec<String> = (0..3)
            .map(|i| {
                store
                    .add_memory(MemoryKind::Activity, &format!("did {i}"), MemorySource::Auto, None)
                    .unwrap()
                    .id
            })
            .collect();
        assert_eq!(store.delete_memories(&ids[..2]).unwrap(), 2);
        assert_eq!(store.count_memories(MemoryKind::Activity).unwrap(), 1);
    }

    #[test]
    fn kinds_and_sources_round_trip() {
        for kind in MemoryKind::ALL {
            assert_eq!(MemoryKind::parse(kind.as_str()), Some(kind));
        }
        for source in [MemorySource::Learned, MemorySource::User, MemorySource::Auto] {
            assert_eq!(MemorySource::parse(source.as_str()), Some(source));
        }
        assert_eq!(MemoryKind::parse("secret"), None);
        assert!(MemoryKind::Digest.is_history() && !MemoryKind::Fact.is_history());
    }

    #[test]
    fn an_older_database_gets_the_memories_table() {
        // A database from before the brain (migrations 0..=7) upgrades.
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let mut store = Store { conn, reports: std::collections::HashMap::new() };
        for (index, sql) in crate::MIGRATIONS[..8].iter().enumerate() {
            let tx = store.conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", index + 1).unwrap();
            tx.commit().unwrap();
        }
        store.migrate().unwrap();
        store
            .add_memory(MemoryKind::Fact, "Works on Windows", MemorySource::Learned, None)
            .unwrap();
        assert_eq!(store.list_memories().unwrap().len(), 1);
    }
}
