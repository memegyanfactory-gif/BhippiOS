//! Caps how many chat turns run at once and queues the rest, first come first served.

use std::collections::{HashSet, VecDeque};

use async_channel::Sender;

/// How many turns may run at once unless the user changes it.
pub const DEFAULT_MAX_RUNNING: usize = 6;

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
    pub(crate) fn request(&mut self, chat_id: &str, grants: &Sender<u64>) -> Request {
        if self.holders.contains(chat_id) {
            return Request::Granted;
        }
        if let Some(waiter) = self.queue.iter().find(|w| w.chat_id == chat_id) {
            return Request::Queued(waiter.ticket);
        }
        if self.queue.is_empty() && self.holders.len() < self.max {
            self.holders.insert(chat_id.to_string());
            return Request::Granted;
        }
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        self.queue.push_back(Waiter {
            chat_id: chat_id.to_string(),
            ticket,
            grants: grants.clone(),
        });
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
        assert_eq!(s.request("a", &a), Request::Granted);
        let Request::Queued(tb) = s.request("b", &b) else { panic!() };
        let Request::Queued(tc) = s.request("c", &c) else { panic!() };
        assert_eq!(s.request("b", &b), Request::Queued(tb));
        assert_eq!(s.queued(), 2);

        drop(b_rx);
        s.release("a");
        assert_eq!(c_rx.try_recv(), Ok(tc));
        assert_eq!((s.running(), s.queued()), (1, 0));

        s.set_max(0);
        assert_eq!(s.max(), 1);
    }
}
