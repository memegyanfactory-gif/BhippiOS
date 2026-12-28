//! The process that exports. It is told what to make, line by line, and says
//! how far it is. Whoever speaks to it is in [`list`](super::list).

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::can::{self, Offer};
use super::run::{Step, Tell, make, threads};
use super::{Ended, Gate, Now, Order};
use crate::host::Word;
use crate::talk::line;

/// To the process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub(super) enum Ask {
    /// One after the other. `id` is a number for it: everything that is said
    /// about it carries it.
    Make {
        id: u64,
        order: Order,
    },
    /// For good, whether it is begun or not.
    Stop {
        id: u64,
    },
    Pause {
        id: u64,
        on: bool,
    },
    /// Behind everything else that runs on this PC.
    Quiet {
        on: bool,
    },
    /// What can be made here? The answer is kept in this folder.
    Can {
        folder: PathBuf,
    },
    #[cfg(test)]
    Die,
}

impl Word for Ask {
    fn line(self) -> String {
        line(&self)
    }
}

/// From the process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub(super) enum Say {
    Now {
        id: u64,
        now: Now,
    },
    /// This one of its files is over.
    File {
        id: u64,
        file: usize,
        ended: Ended,
    },
    /// All of it is.
    Over {
        id: u64,
    },
    /// These sources are being read. When the process dies, one of them may
    /// be why.
    Reads {
        files: Vec<PathBuf>,
    },
    Can {
        folder: PathBuf,
        offers: Vec<Offer>,
    },
}

#[derive(Default)]
struct List {
    next: VecDeque<(u64, Order)>,
    /// For all that are not over.
    gates: Vec<(u64, Arc<Gate>)>,
    quiet: bool,
    over: bool,
}

#[derive(Default)]
struct Hands {
    list: Mutex<List>,
    bell: Condvar,
}

impl Hands {
    fn list(&self) -> MutexGuard<'_, List> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn gate(&self, id: u64) -> Option<Arc<Gate>> {
        self.list().gates.iter().find(|g| g.0 == id).map(|g| g.1.clone())
    }
}

/// Exports what is asked for until there is nothing more to read. What was
/// not finished by then goes on the next time it is asked for.
pub fn serve(input: impl BufRead, output: impl Write + Send + 'static) {
    behind(false);
    #[cfg(windows)]
    super::cores::keep_together();
    let output = Mutex::new(output);
    let say: Arc<dyn Fn(Say) + Send + Sync> = Arc::new(move |s| {
        let mut out = output.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = out.write_all(line(&s).as_bytes()).and_then(|()| out.flush());
    });
    let hands = Hands::default();
    std::thread::scope(|s| {
        s.spawn(|| work(&hands, &say));
        for text in input.lines() {
            let Ok(text) = text else { break };
            let Ok(ask) = serde_json::from_str(&text) else { continue };
            match ask {
                Ask::Make { id, order } => {
                    let gate = Arc::new(Gate::default());
                    let mut l = hands.list();
                    gate.quiet(l.quiet);
                    l.gates.push((id, gate));
                    l.next.push_back((id, order));
                    drop(l);
                    hands.bell.notify_all();
                }
                Ask::Stop { id } => hands.gate(id).into_iter().for_each(|g| g.stop()),
                Ask::Pause { id, on } => hands.gate(id).into_iter().for_each(|g| g.pause(on)),
                Ask::Quiet { on } => {
                    behind(on);
                    let mut l = hands.list();
                    l.quiet = on;
                    l.gates.iter().for_each(|g| g.1.quiet(on));
                }
                #[cfg(test)]
                Ask::Die => std::process::abort(),
                // Nobody waits for an export to be over to be told this.
                Ask::Can { folder } => {
                    let say = &say;
                    s.spawn(move || {
                        let offers = can::offers(&folder);
                        say(Say::Can { folder, offers });
                    });
                }
            }
        }
        let mut l = hands.list();
        l.over = true;
        l.gates.iter().for_each(|g| g.1.stop());
        drop(l);
        hands.bell.notify_all();
    });
}

fn work(hands: &Hands, say: &Arc<dyn Fn(Say) + Send + Sync>) {
    loop {
        let mut l = hands.list();
        let (id, order) = loop {
            if l.over {
                return;
            }
            match l.next.pop_front() {
                Some(next) => break next,
                None => l = hands.bell.wait(l).unwrap_or_else(PoisonError::into_inner),
            }
        };
        drop(l);
        let to = say.clone();
        let tell: Tell = Arc::new(move |step| {
            to(match step {
                Step::Now(now) => Say::Now { id, now },
                Step::File(file, ended) => Say::File { id, file, ended },
                Step::Reads(files) => Say::Reads { files },
            });
        });
        let gate = hands.gate(id).unwrap_or_default();
        // What fell over may have left anything behind: the next process
        // begins afresh, and goes on where this one was.
        if catch_unwind(AssertUnwindSafe(|| make(&order, &gate, threads(), &tell))).is_err() {
            std::process::abort();
        }
        hands.list().gates.retain(|g| g.0 != id);
        say(Say::Over { id });
    }
}

/// Somebody works on this PC meanwhile: this comes after everything else, and
/// in quiet only when nothing else is done at all. FFmpeg gets the same.
#[cfg(windows)]
pub(crate) fn behind(all: bool) {
    use windows::Win32::System::Threading::{
        BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, IDLE_PRIORITY_CLASS, SetPriorityClass,
    };
    let class = if all { IDLE_PRIORITY_CLASS } else { BELOW_NORMAL_PRIORITY_CLASS };
    // SAFETY: this process's own handle.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), class) };
}

#[cfg(not(windows))]
pub(crate) fn behind(_: bool) {}
