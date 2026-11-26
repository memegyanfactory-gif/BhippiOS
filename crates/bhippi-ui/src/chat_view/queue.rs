//! What the composer does with a message while a turn runs (pure logic):
//! Enter queues it (sent by itself when the turn ends, one per turn), Tab
//! steers (stops the turn and sends it at once). Queued messages show as
//! chips above the composer and can be removed.

/// A message waiting for the current turn to end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedMessage {
    pub id: u64,
    pub text: String,
}

/// What the view should do after a key press in the composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerAction {
    /// Nothing to send (empty text, or Tab with no turn running).
    Nothing,
    /// Send now (no turn runs).
    Send(String),
    /// Kept for after the turn, under this id.
    Queued(u64),
    /// Stop the turn, then send this.
    Steer(String),
}

#[derive(Debug, Clone, Default)]
pub struct SendQueue {
    items: Vec<QueuedMessage>,
    next_id: u64,
    /// A steering message was sent and its turn has not started yet: the
    /// end of the interrupted turn must not release the queue.
    steering: bool,
}

impl SendQueue {
    pub fn items(&self) -> &[QueuedMessage] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Enter. `busy`: a turn runs (or waits for a slot, or for the user).
    pub fn submit(&mut self, text: &str, busy: bool) -> ComposerAction {
        let text = text.trim();
        if text.is_empty() {
            return ComposerAction::Nothing;
        }
        if !busy {
            return ComposerAction::Send(text.to_string());
        }
        self.next_id += 1;
        self.items.push(QueuedMessage { id: self.next_id, text: text.to_string() });
        ComposerAction::Queued(self.next_id)
    }

    /// Tab: steers when a turn runs and there is text; otherwise Tab keeps
    /// its usual meaning (`Nothing`).
    pub fn steer(&mut self, text: &str, busy: bool) -> ComposerAction {
        let text = text.trim();
        if text.is_empty() || !busy {
            return ComposerAction::Nothing;
        }
        self.steering = true;
        ComposerAction::Steer(text.to_string())
    }

    /// A user message reached the transcript: a steering message's turn has begun.
    pub fn user_message_seen(&mut self) {
        self.steering = false;
    }

    /// The running turn ended. `ok`: it finished (not with an error), so the
    /// next queued message goes out; after an error the queue waits for the
    /// user. Returns the message to send.
    pub fn turn_ended(&mut self, ok: bool) -> Option<String> {
        if self.steering || !ok || self.items.is_empty() {
            return None;
        }
        Some(self.items.remove(0).text)
    }

    /// Removes a queued message (its chip's ×). False when it is gone already.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != before
    }

    /// Forgets everything (another chat was loaded).
    pub fn clear(&mut self) {
        self.items.clear();
        self.steering = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_sends_when_idle_and_queues_while_busy() {
        let mut queue = SendQueue::default();
        assert_eq!(queue.submit("  ", false), ComposerAction::Nothing);
        assert_eq!(queue.submit(" hi ", false), ComposerAction::Send("hi".into()));
        assert!(queue.is_empty());
        assert_eq!(queue.submit("one", true), ComposerAction::Queued(1));
        assert_eq!(queue.submit("two", true), ComposerAction::Queued(2));
        assert_eq!(
            queue.items().iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
    }

    #[test]
    fn each_finished_turn_releases_one_message_in_order() {
        let mut queue = SendQueue::default();
        queue.submit("one", true);
        queue.submit("two", true);
        assert_eq!(queue.turn_ended(true).as_deref(), Some("one"));
        assert_eq!(queue.turn_ended(true).as_deref(), Some("two"));
        assert_eq!(queue.turn_ended(true), None);
    }

    #[test]
    fn a_failed_turn_keeps_the_queue() {
        let mut queue = SendQueue::default();
        queue.submit("one", true);
        assert_eq!(queue.turn_ended(false), None);
        assert_eq!(queue.items().len(), 1);
    }

    #[test]
    fn tab_steers_only_while_busy() {
        let mut queue = SendQueue::default();
        assert_eq!(queue.steer("now", false), ComposerAction::Nothing);
        assert_eq!(queue.steer("", true), ComposerAction::Nothing);
        queue.submit("later", true);
        assert_eq!(queue.steer("now", true), ComposerAction::Steer("now".into()));
        // The interrupted turn ends: the queue waits for the steering turn.
        assert_eq!(queue.turn_ended(true), None);
        queue.user_message_seen();
        // The steering turn ends: now the queued message goes.
        assert_eq!(queue.turn_ended(true).as_deref(), Some("later"));
    }

    #[test]
    fn chips_can_be_removed() {
        let mut queue = SendQueue::default();
        let ComposerAction::Queued(one) = queue.submit("one", true) else { panic!() };
        queue.submit("two", true);
        assert!(queue.remove(one));
        assert!(!queue.remove(one));
        assert_eq!(queue.turn_ended(true).as_deref(), Some("two"));
        queue.submit("three", true);
        queue.clear();
        assert!(queue.is_empty());
    }
}
