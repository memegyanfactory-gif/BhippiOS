//! Messages one chat sends another (the Orchestrator's `chat_send`, a
//! parent's `subchat_send`). They reach the receiving agent as a user
//! message whose first line says who sent it, so the agent knows it is not
//! the user speaking, and the transcript shows it as a "Received message
//! from Venus" card instead of the user's own bubble.

/// How such a message starts.
const HEAD: &str = "[Message from another chat: ";

/// A message from another chat, as read back from a user message's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayedMessage {
    /// The sending chat's id (empty when unknown).
    pub chat_id: String,
    /// Its name as shown ("Venus", "Orchestrator").
    pub chat_name: String,
    /// What it said.
    pub body: String,
}

/// `text` as sent by the chat `chat_name` (`chat_id`): the sender on the
/// first line, then the text.
pub fn relay_message(chat_id: &str, chat_name: &str, text: &str) -> String {
    // The name ends at " (" and the line at "]": keep both out of it.
    let name: String =
        chat_name.chars().filter(|c| !matches!(c, '(' | ')' | '[' | ']' | '\n')).collect();
    let name = name.trim();
    let name = if name.is_empty() { "Another chat" } else { name };
    format!("{HEAD}{name} ({chat_id})]\n\n{text}")
}

/// Reads a message written by [`relay_message`]; `None` for anything else.
pub fn parse_relayed(text: &str) -> Option<RelayedMessage> {
    let rest = text.strip_prefix(HEAD)?;
    let (head, body) = rest.split_once("]\n")?;
    let (name, id) = head.rsplit_once(" (")?;
    let id = id.strip_suffix(')')?;
    if name.is_empty() || name.contains('\n') {
        return None;
    }
    Some(RelayedMessage {
        chat_id: id.to_string(),
        chat_name: name.to_string(),
        body: body.trim_start_matches('\n').to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relayed_message_reads_back() {
        let text = relay_message("c-12", "Venus", "Run the tests.\nThen report.");
        assert!(text.starts_with("[Message from another chat: Venus (c-12)]\n\n"));
        assert_eq!(
            parse_relayed(&text),
            Some(RelayedMessage {
                chat_id: "c-12".into(),
                chat_name: "Venus".into(),
                body: "Run the tests.\nThen report.".into(),
            })
        );
    }

    #[test]
    fn odd_names_and_bodies_survive() {
        let text = relay_message("", "My (old) [chat]", "see [docs]\n(here)");
        let read = parse_relayed(&text).unwrap();
        assert_eq!(read.chat_name, "My old chat");
        assert_eq!(read.chat_id, "");
        assert_eq!(read.body, "see [docs]\n(here)");
        assert_eq!(
            parse_relayed(&relay_message("x", " ", "hi")).unwrap().chat_name,
            "Another chat"
        );
    }

    #[test]
    fn the_users_own_messages_are_not_relayed_ones() {
        assert_eq!(parse_relayed("fix the build"), None);
        assert_eq!(parse_relayed("[Message from another chat: no end"), None);
        assert_eq!(parse_relayed("[note] hello"), None);
    }
}
