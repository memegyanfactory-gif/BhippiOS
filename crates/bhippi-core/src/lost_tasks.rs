//! Background tasks whose session is gone. Only the session that started a
//! subagent or background command hears how it ends; when that session goes
//! (its CLI exits, the chat moves to a new session, Bhippi closes) nobody
//! will, so the task would show "Running" forever. Each such task gets a
//! `TaskEnded` with [`TaskStatus::Unknown`] instead: it ended as far as
//! Bhippi can tell, and how is not known.

use std::collections::BTreeSet;

use bhippi_protocol::{AgentEvent, TaskStatus};

/// The summary of a task whose session ended while Bhippi ran.
pub(crate) const SESSION_ENDED: &str = "Its session ended before it reported back.";
/// The summary of a task left running when Bhippi last closed.
pub(crate) const APP_CLOSED: &str = "Bhippi closed before it reported back.";

/// The ending recorded for a task nobody will hear from again.
pub(crate) fn lost(task_id: String, summary: &str) -> AgentEvent {
    AgentEvent::TaskEnded {
        task_id,
        status: TaskStatus::Unknown,
        duration_ms: None,
        summary: Some(summary.to_owned()),
    }
}

/// The tasks a live session started and has not ended, by id.
#[derive(Debug, Default)]
pub(crate) struct OpenTasks(BTreeSet<String>);

impl OpenTasks {
    /// Follows one event the session sent (only top-level tasks: a
    /// subagent's own tasks end with it).
    pub(crate) fn observe(&mut self, event: &AgentEvent) {
        match event {
            AgentEvent::TaskStarted { task_id, .. } => {
                self.0.insert(task_id.clone());
            }
            AgentEvent::TaskEnded { task_id, .. } => {
                self.0.remove(task_id);
            }
            _ => {}
        }
    }

    /// The open ones, forgetting them.
    pub(crate) fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.0).into_iter().collect()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

/// The tasks in a stored log (chat id, event; in order per chat) that
/// started and never ended: (chat id, task id).
pub(crate) fn unended(
    events: impl IntoIterator<Item = (String, AgentEvent)>,
) -> Vec<(String, String)> {
    let mut open: BTreeSet<(String, String)> = BTreeSet::new();
    for (chat_id, event) in events {
        match event {
            AgentEvent::TaskStarted { task_id, .. } => {
                open.insert((chat_id, task_id));
            }
            AgentEvent::TaskEnded { task_id, .. } => {
                open.remove(&(chat_id, task_id));
            }
            _ => {}
        }
    }
    open.into_iter().collect()
}

/// At start-up no session of a previous run is alive: every task it left
/// running ends as unknown. Returns how many.
pub(crate) fn end_unended(store: &mut bhippi_store::Store) -> bhippi_store::Result<usize> {
    let events = store.events_since(0, &["task-started", "task-ended"])?;
    let open = unended(events);
    for (chat_id, task_id) in &open {
        store.append_event(chat_id, &lost(task_id.clone(), APP_CLOSED))?;
    }
    Ok(open.len())
}

#[cfg(test)]
mod tests {
    use bhippi_protocol::TaskKind;

    use super::*;

    fn started(id: &str) -> AgentEvent {
        AgentEvent::TaskStarted {
            task_id: id.into(),
            kind: TaskKind::Command,
            description: "Push to main".into(),
            subagent_type: None,
            model: None,
            started_at_ms: Some(1_797_007_084_519),
            stoppable: true,
        }
    }

    fn ended(id: &str) -> AgentEvent {
        AgentEvent::TaskEnded {
            task_id: id.into(),
            status: TaskStatus::Completed,
            duration_ms: Some(5),
            summary: None,
        }
    }

    #[test]
    fn open_tasks_follow_starts_and_ends() {
        let mut open = OpenTasks::default();
        open.observe(&started("a"));
        // Sent again when it becomes stoppable: still one task.
        open.observe(&started("a"));
        open.observe(&started("b"));
        open.observe(&ended("b"));
        open.observe(&AgentEvent::TaskEvent {
            task_id: "a".into(),
            event: Box::new(started("nested")),
            at_ms: None,
        });
        assert_eq!(open.len(), 1);
        assert_eq!(open.take(), vec!["a".to_string()]);
        assert!(open.take().is_empty());
    }

    #[test]
    fn unended_tasks_per_chat() {
        let log = vec![
            ("c1".to_string(), started("toolu_ship")),
            ("c1".to_string(), started("toolu_ship")),
            ("c1".to_string(), started("toolu_build")),
            ("c2".to_string(), started("toolu_ship")),
            ("c1".to_string(), ended("toolu_build")),
            ("c2".to_string(), ended("toolu_ship")),
        ];
        assert_eq!(unended(log), vec![("c1".to_string(), "toolu_ship".to_string())]);
        assert!(matches!(
            lost("t".into(), SESSION_ENDED),
            AgentEvent::TaskEnded { status: TaskStatus::Unknown, duration_ms: None, .. }
        ));
    }
}
