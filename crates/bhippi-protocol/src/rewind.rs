//! What is left of a chat's log after its conversation was rewound.
//!
//! A rewind never deletes stored events: the core appends a
//! [`AgentEvent::ConversationRewound`] marker, and everything from the named
//! user message up to the marker no longer counts, for the transcript and for
//! any history the core hands an agent.

use crate::AgentEvent;

/// The events that still count: each rewind marker drops its user message
/// and everything after it (up to the marker itself). Markers with an
/// `error` (an adapter's failed answer) and markers naming a message that is
/// not there change nothing.
pub fn visible_events(events: impl IntoIterator<Item = AgentEvent>) -> Vec<AgentEvent> {
    visible_by(events.into_iter().collect(), |event| event)
}

/// [`visible_events`] for items that carry an event (e.g. with their time).
pub fn visible_by<T>(items: Vec<T>, event: impl Fn(&T) -> &AgentEvent) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(items.len());
    for item in items {
        if let AgentEvent::ConversationRewound { message_id, error } = event(&item) {
            if error.is_none()
                && let Some(at) = out.iter().rposition(|kept| {
                    matches!(event(kept), AgentEvent::UserMessage { message_id: id, .. } if id == message_id)
                })
            {
                out.truncate(at);
            }
            continue;
        }
        out.push(item);
    }
    out
}

/// Whether the log has any rewind marker (a cheap check before filtering).
pub fn has_rewinds<'a>(events: impl IntoIterator<Item = &'a AgentEvent>) -> bool {
    events.into_iter().any(|e| matches!(e, AgentEvent::ConversationRewound { error: None, .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str) -> AgentEvent {
        AgentEvent::UserMessage { message_id: id.into(), text: id.into(), files: Vec::new() }
    }

    fn reply(text: &str) -> AgentEvent {
        AgentEvent::MessageDone { message_id: format!("a-{text}"), text: text.into() }
    }

    fn rewound(id: &str) -> AgentEvent {
        AgentEvent::ConversationRewound { message_id: id.into(), error: None }
    }

    #[test]
    fn a_rewind_drops_its_message_and_everything_after() {
        let log = vec![user("u1"), reply("one"), user("u2"), reply("two"), rewound("u2")];
        assert_eq!(visible_events(log), vec![user("u1"), reply("one")]);
    }

    #[test]
    fn messages_after_the_marker_stay() {
        let log = vec![
            user("u1"),
            reply("one"),
            user("u2"),
            reply("two"),
            rewound("u2"),
            user("u3"),
            reply("three"),
        ];
        assert_eq!(visible_events(log), vec![user("u1"), reply("one"), user("u3"), reply("three")]);
    }

    #[test]
    fn rewinds_nest() {
        let log = vec![
            user("u1"),
            reply("one"),
            user("u2"),
            rewound("u2"),
            user("u3"),
            reply("three"),
            rewound("u1"),
            user("u4"),
        ];
        assert_eq!(visible_events(log), vec![user("u4")]);
    }

    #[test]
    fn failed_or_unknown_rewinds_change_nothing() {
        let failed =
            AgentEvent::ConversationRewound { message_id: "u1".into(), error: Some("no".into()) };
        let log = vec![user("u1"), reply("one"), failed, rewound("nope")];
        assert_eq!(visible_events(log), vec![user("u1"), reply("one")]);
    }

    #[test]
    fn works_on_timed_pairs() {
        let log = vec![(user("u1"), 1), (reply("one"), 2), (rewound("u1"), 3), (user("u2"), 4)];
        let kept = visible_by(log, |(e, _)| e);
        assert_eq!(kept, vec![(user("u2"), 4)]);
        assert!(has_rewinds(&[rewound("u1")]));
        assert!(!has_rewinds(&[user("u1")]));
    }
}
