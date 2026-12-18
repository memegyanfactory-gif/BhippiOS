//! Caps how many chat turns run at once and queues the rest. The Orchestrator,
//! which the user talks to directly, never waits; chats the user started go
//! ahead of sub-chats an agent started; otherwise first come, first served.

use std::collections::{HashSet, VecDeque};

use async_channel::Sender;

/// How many turns may run at once unless the user changes it. A turn mostly
/// waits on the network, so this is not what loads the machine; raised from
/// 6 (owner, 2026-12-18: chats sat "waiting for a free slot" behind helpers).
pub const DEFAULT_MAX_RUNNING: usize = 10;

/// Who is asking for a slot, most urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Priority {
    /// The Orchestrator: the user is waiting on it, so it runs at once, even
    /// above the cap (owner, 2026-12-18: it sat queued behind helper chats).
    Lead,
    /// A chat the user started or handed off: queued ahead of sub-chats.
    User,
    /// A sub-chat or a chat the Orchestrator started.
    Background,
}

/// What [`Scheduler::request`] decided.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// The slot is the caller's now.
    Granted,
    /// The ticket arrives on the caller's grant channel when a slot frees up.
    Queued(u64),
}

struct Waiter {
    chat_id: String,
    priority: Priority,
    ticket: u64,
    grants: Sender<u64>,
}

/// One slot per chat at most. A chat holds its slot from the moment its message
/// is handed to the agent until the turn ends; see [`crate::Core::set_max_running`].
pub(crate) struct Scheduler {
    max: usize,
    holders: HashSet<String>,
    queue: VecDeque<Waiter>,
    next_ticket: u64,
}

impl Scheduler {
    pub(crate) fn new(max: usize) -> Self {
        Self { max: max.max(1), holders: HashSet::new(), queue: VecDeque::new(), next_ticket: 1 }
    }

    pub(crate) fn max(&self) -> usize {
        self.max
    }

    pub(crate) fn running(&self) -> usize {
        self.holders.len()
    }

    pub(crate) fn queued(&self) -> usize {
        self.queue.len()
    }

    /// A lower limit never stops running turns; it only delays queued ones.
    pub(crate) fn set_max(&mut self, max: usize) {
        self.max = max.max(1);
        self.fill();
    }

    /// Takes a free slot now, or joins the back of the queue. A chat already
    /// waiting keeps its place and gets a fresh ticket only if it was not queued.
    pub(crate) fn request(
        &mut self,
        chat_id: &str,
        priority: Priority,
        grants: &Sender<u64>,
    ) -> Request {
        if self.holders.contains(chat_id) {
            return Request::Granted;
        }
        if priority == Priority::Lead {
            self.dequeue(chat_id);
            self.holders.insert(chat_id.to_string());
            return Request::Granted;
        }
        if let Some(waiter) = self.queue.iter().find(|w| w.chat_id == chat_id) {
            return Request::Queued(waiter.ticket);
        }
        let ahead = self.queue.iter().any(|w| w.priority <= priority);
        if !ahead && self.holders.len() < self.max {
            self.holders.insert(chat_id.to_string());
            return Request::Granted;
        }
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        // Behind every waiter at least as urgent, ahead of the rest.
        let at = self.queue.iter().position(|w| w.priority > priority).unwrap_or(self.queue.len());
        self.queue.insert(
            at,
            Waiter { chat_id: chat_id.to_string(), priority, ticket, grants: grants.clone() },
        );
        Request::Queued(ticket)
    }

    /// Frees the chat's slot, if it holds one, and hands it to the next waiter.
    pub(crate) fn release(&mut self, chat_id: &str) {
        if self.holders.remove(chat_id) {
            self.fill();
        }
    }

    /// Takes the chat out of the queue without touching a slot it holds.
    pub(crate) fn dequeue(&mut self, chat_id: &str) {
        self.queue.retain(|w| w.chat_id != chat_id);
    }

    /// The chat wants nothing any more: out of the queue, and a slot granted
    /// to it (perhaps still in flight to its actor) is given to the next waiter.
    pub(crate) fn forget(&mut self, chat_id: &str) {
        self.dequeue(chat_id);
        self.release(chat_id);
    }

    fn fill(&mut self) {
        while self.holders.len() < self.max {
            let Some(waiter) = self.queue.pop_front() else { return };
            // A closed channel means the chat's actor is gone; skip it.
            if waiter.grants.try_send(waiter.ticket).is_ok() {
                self.holders.insert(waiter.chat_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_in_order_and_skips_departed_waiters() {
        let mut s = Scheduler::new(1);
        let (a, _a_rx) = async_channel::unbounded();
        let (b, b_rx) = async_channel::unbounded();
        let (c, c_rx) = async_channel::unbounded();
        let bg = Priority::Background;
        assert_eq!(s.request("a", bg, &a), Request::Granted);
        let Request::Queued(tb) = s.request("b", bg, &b) else { panic!() };
        let Request::Queued(tc) = s.request("c", bg, &c) else { panic!() };
        assert_eq!(s.request("b", bg, &b), Request::Queued(tb));
        assert_eq!(s.queued(), 2);

        drop(b_rx);
        s.release("a");
        assert_eq!(c_rx.try_recv(), Ok(tc));
        assert_eq!((s.running(), s.queued()), (1, 0));

        s.set_max(0);
        assert_eq!(s.max(), 1);
    }

    /// Owner, 2026-12-18: with every slot taken by helper sub-chats, the
    /// Orchestrator's message sat queued. It now runs at once, and the user's
    /// own chats go ahead of queued sub-chats.
    #[test]
    fn the_lead_never_waits_and_user_chats_go_before_sub_chats() {
        let mut s = Scheduler::new(2);
        let ch = || async_channel::unbounded::<u64>();
        let ((h1, _r1), (h2, _r2)) = (ch(), ch());
        let ((sub, sub_rx), (user, user_rx), (user2, user2_rx), (lead, _rl)) =
            (ch(), ch(), ch(), ch());
        assert_eq!(s.request("h1", Priority::Background, &h1), Request::Granted);
        assert_eq!(s.request("h2", Priority::Background, &h2), Request::Granted);
        let Request::Queued(t_sub) = s.request("sub", Priority::Background, &sub) else { panic!() };
        let Request::Queued(t_user) = s.request("user", Priority::User, &user) else { panic!() };
        let Request::Queued(t_user2) = s.request("user2", Priority::User, &user2) else { panic!() };

        // Over the cap, at once.
        assert_eq!(s.request("lead", Priority::Lead, &lead), Request::Granted);
        assert_eq!((s.running(), s.queued()), (3, 3));
        // Freed slots go to the user's chats first, in their order.
        s.release("lead");
        assert!(user_rx.try_recv().is_err(), "still at the cap of 2");
        s.release("h1");
        assert_eq!(user_rx.try_recv(), Ok(t_user));
        s.release("h2");
        assert_eq!(user2_rx.try_recv(), Ok(t_user2));
        assert!(sub_rx.try_recv().is_err());
        s.release("user");
        assert_eq!(sub_rx.try_recv(), Ok(t_sub));
        // A user chat does not jump a running one, only the queue.
        assert_eq!(s.request("late", Priority::User, &ch().0), Request::Queued(4));
    }
}
