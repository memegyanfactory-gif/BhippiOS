//! Approval cards for what Bhippi's own tools must ask about first (a
//! headless app run, a download or a program run through computer use).
//! A tool call waits in [`Approvals::ask`] while the app shows the card;
//! the user's answer (or the timeout) releases it.

use std::collections::HashSet;
use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// How long a card waits before it counts as "no".
pub const ASK_TIMEOUT: Duration = Duration::from_secs(300);

/// Kinds asked about every time: an "Always for this chat" answer counts
/// as "Allow once" for them (deleting, sending, paying, installing).
pub fn asks_every_time(kind: &str) -> bool {
    matches!(
        kind,
        "delete" | "delete_chat" | "change_setting" | "send" | "pay" | "install" | "blender"
    )
}

/// A card waiting for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalPrompt {
    pub id: u64,
    pub chat_id: String,
    /// The chat's name ("Saturn").
    pub chat_name: String,
    /// What kind of thing is asked ("headless", "run", "download"); an
    /// "Always for this chat" answer covers this kind.
    pub kind: String,
    /// "Saturn wants to run Blender headless".
    pub title: String,
    /// The command or action, as it will happen.
    pub detail: String,
    /// Pictures to look at, with their labels (a game's visual round).
    pub pictures: Vec<(String, std::path::PathBuf)>,
}

/// The kind of the Yes/No card before the Orchestrator deletes chats or a
/// project.
pub const DELETE_CHAT: &str = "delete_chat";
/// The kind of the Yes/No card before the Orchestrator changes a setting
/// that gives agents or phones more reach (or a chat's mode to full auto).
pub const CHANGE_SETTING: &str = "change_setting";

/// The buttons of a plain Yes/No card (no, yes), for the kinds that are one.
pub fn yes_no(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind {
        DELETE_CHAT => Some(("No", "Yes, delete")),
        CHANGE_SETTING => Some(("No", "Yes, change it")),
        _ => None,
    }
}

/// The kind of a card that asks for an opinion, not for leave.
pub const VISUAL_ROUND: &str = "visual_round";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalAnswer {
    Once,
    /// This chat, this kind, until Bhippi restarts.
    Always,
    Deny,
}

struct Waiting {
    prompt: ApprovalPrompt,
    reply: mpsc::Sender<(ApprovalAnswer, String)>,
}

#[derive(Default)]
struct State {
    next: u64,
    waiting: Vec<Waiting>,
    always: HashSet<(String, String)>,
}

/// The cards, shared by the tools and the app.
pub struct Approvals {
    state: Mutex<State>,
    changes: async_channel::Sender<()>,
    receiver: async_channel::Receiver<()>,
}

impl Default for Approvals {
    fn default() -> Self {
        Self::new()
    }
}

impl Approvals {
    pub fn new() -> Self {
        let (changes, receiver) = async_channel::unbounded();
        Self { state: Mutex::new(State::default()), changes, receiver }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ticks whenever the waiting cards change.
    pub fn changes(&self) -> async_channel::Receiver<()> {
        self.receiver.clone()
    }

    /// The cards waiting now, oldest first.
    pub fn pending(&self) -> Vec<ApprovalPrompt> {
        self.state().waiting.iter().map(|w| w.prompt.clone()).collect()
    }

    /// Whether "Always" was answered for this chat and kind.
    pub fn always(&self, chat_id: &str, kind: &str) -> bool {
        self.state().always.contains(&(chat_id.to_string(), kind.to_string()))
    }

    /// Shows a card and waits for the answer: true for Once or Always.
    /// No answer within `timeout` is a no.
    pub fn ask(
        &self,
        chat_id: &str,
        chat_name: &str,
        kind: &str,
        title: &str,
        detail: &str,
        timeout: Duration,
    ) -> bool {
        if !asks_every_time(kind) && self.always(chat_id, kind) {
            return true;
        }
        let prompt = ApprovalPrompt {
            id: 0,
            chat_id: chat_id.into(),
            chat_name: chat_name.into(),
            kind: kind.into(),
            title: title.into(),
            detail: detail.into(),
            pictures: Vec::new(),
        };
        self.show(prompt, timeout).is_some_and(|(a, _)| a != ApprovalAnswer::Deny)
    }

    /// Shows a card (its id is given here) and waits: the answer and what the
    /// user wrote with it, or `None` when nobody answered within `timeout`.
    pub fn show(
        &self,
        mut prompt: ApprovalPrompt,
        timeout: Duration,
    ) -> Option<(ApprovalAnswer, String)> {
        let (reply, answer) = mpsc::channel();
        let id = {
            let mut state = self.state();
            state.next += 1;
            let id = state.next;
            prompt.id = id;
            state.waiting.push(Waiting { prompt, reply });
            id
        };
        let _ = self.changes.try_send(());
        let answer = answer.recv_timeout(timeout).ok();
        // Gone after an answer already; after a timeout, take it down.
        let removed = {
            let mut state = self.state();
            let before = state.waiting.len();
            state.waiting.retain(|w| w.prompt.id != id);
            before != state.waiting.len()
        };
        if removed {
            let _ = self.changes.try_send(());
        }
        answer
    }

    /// The user's answer to card `id`. False when it is no longer waiting.
    pub fn answer(&self, id: u64, answer: ApprovalAnswer) -> bool {
        self.answer_with(id, answer, String::new())
    }

    /// As [`Self::answer`], with the user's own words.
    pub fn answer_with(&self, id: u64, answer: ApprovalAnswer, words: String) -> bool {
        let waiting = {
            let mut state = self.state();
            let Some(at) = state.waiting.iter().position(|w| w.prompt.id == id) else {
                return false;
            };
            let waiting = state.waiting.remove(at);
            if answer == ApprovalAnswer::Always && !asks_every_time(&waiting.prompt.kind) {
                state.always.insert((waiting.prompt.chat_id.clone(), waiting.prompt.kind.clone()));
            }
            waiting
        };
        let _ = waiting.reply.send((answer, words));
        let _ = self.changes.try_send(());
        true
    }

    /// The chat was stopped or its session ended: its cards go, and what
    /// waited on them gets a no.
    pub fn cancel_chat(&self, chat_id: &str) {
        let gone = {
            let mut state = self.state();
            let before = state.waiting.len();
            // Dropping its `reply` ends the wait in `show`.
            state.waiting.retain(|w| w.prompt.chat_id != chat_id);
            before != state.waiting.len()
        };
        if gone {
            let _ = self.changes.try_send(());
        }
    }

    /// The smoke run's made-up card (nobody waits on it).
    pub fn demo(&self, prompt: ApprovalPrompt) {
        let (reply, _) = mpsc::channel();
        self.state().waiting.push(Waiting { prompt, reply });
        let _ = self.changes.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn wait_for_card(approvals: &Approvals) -> ApprovalPrompt {
        for _ in 0..200 {
            if let Some(card) = approvals.pending().first() {
                return card.clone();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no card");
    }

    #[test]
    fn a_call_waits_for_the_answer() {
        let approvals = Arc::new(Approvals::new());
        let asking = approvals.clone();
        let call = std::thread::spawn(move || {
            asking.ask("c1", "Saturn", "headless", "Saturn wants…", "blender -b", ASK_TIMEOUT)
        });
        let card = wait_for_card(&approvals);
        assert_eq!(card.chat_name, "Saturn");
        assert!(approvals.answer(card.id, ApprovalAnswer::Once));
        assert!(call.join().unwrap());
        assert!(approvals.pending().is_empty());
        assert!(!approvals.answer(card.id, ApprovalAnswer::Once), "already answered");
        assert!(!approvals.always("c1", "headless"));
    }

    #[test]
    fn a_stopped_chats_cards_go_and_answer_no() {
        let approvals = Arc::new(Approvals::new());
        let ask = |chat: &'static str| {
            let asking = approvals.clone();
            std::thread::spawn(move || asking.ask(chat, "Saturn", "run", "t", "d", ASK_TIMEOUT))
        };
        let (stopped, other) = (ask("c1"), ask("c2"));
        while approvals.pending().len() < 2 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let card = approvals.pending().into_iter().find(|p| p.chat_id == "c1").unwrap();
        approvals.cancel_chat("c1");
        assert!(!stopped.join().unwrap());
        assert!(!approvals.answer(card.id, ApprovalAnswer::Once), "too late to allow it");
        let left = approvals.pending();
        assert_eq!(left.len(), 1);
        assert!(approvals.answer(left[0].id, ApprovalAnswer::Once));
        assert!(other.join().unwrap());
    }

    #[test]
    fn deny_always_and_timeout() {
        let approvals = Arc::new(Approvals::new());
        let asking = approvals.clone();
        let call =
            std::thread::spawn(move || asking.ask("c1", "Saturn", "run", "t", "d", ASK_TIMEOUT));
        approvals.answer(wait_for_card(&approvals).id, ApprovalAnswer::Deny);
        assert!(!call.join().unwrap());

        let asking = approvals.clone();
        let call =
            std::thread::spawn(move || asking.ask("c1", "Saturn", "run", "t", "d", ASK_TIMEOUT));
        approvals.answer(wait_for_card(&approvals).id, ApprovalAnswer::Always);
        assert!(call.join().unwrap());
        // Asked again: no card, straight yes; another chat or kind still asks.
        assert!(approvals.ask("c1", "Saturn", "run", "t", "d", Duration::ZERO));
        assert!(!approvals.ask("c2", "Venus", "run", "t", "d", Duration::from_millis(10)));
        assert!(!approvals.ask("c1", "Saturn", "download", "t", "d", Duration::from_millis(10)));
        assert!(approvals.pending().is_empty(), "timed-out cards are taken down");
    }

    #[test]
    fn deleting_and_sending_ask_every_time() {
        let approvals = Arc::new(Approvals::new());
        for kind in ["delete", "send", "pay", "install"] {
            let asking = approvals.clone();
            let call =
                std::thread::spawn(move || asking.ask("c1", "Saturn", kind, "t", "d", ASK_TIMEOUT));
            // Even an "Always" answer allows only this one.
            approvals.answer(wait_for_card(&approvals).id, ApprovalAnswer::Always);
            assert!(call.join().unwrap());
            assert!(!approvals.always("c1", kind), "{kind}");
            assert!(!approvals.ask("c1", "Saturn", kind, "t", "d", Duration::from_millis(10)));
        }
        assert!(!asks_every_time("run") && !asks_every_time("download"));
    }
}
