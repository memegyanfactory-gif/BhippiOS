//! A player in a process of its own. When a film kills it, it is started
//! again and stands where it was; a film that does so twice is not opened a
//! third time.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crate::host::{Heard, Host, Program, Word};
use crate::talk::{Ask, Said, Say, Trouble};

pub struct Remote {
    line: Arc<Line>,
}

struct Line {
    host: Mutex<Option<Host<Ask>>>,
    kept: Mutex<Kept>,
}

/// What it has to be told when it starts again.
struct Kept {
    /// The number of the last one that was opened.
    number: u64,
    film: Option<(PathBuf, Option<PathBuf>)>,
    /// So often this film took it down.
    deaths: u32,
    at: i64,
    rest: Vec<Ask>,
}

impl Word for Ask {
    fn replaces(&self, before: &Self) -> bool {
        use Ask::{Room, Seek, Volume};
        matches!(
            (self, before),
            (Seek { .. }, Seek { .. })
                | (Room { .. }, Room { .. })
                | (Volume { .. }, Volume { .. })
        )
    }
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Remote {
    /// `hear` is called by a thread of its own.
    pub fn start(program: Program, mut hear: impl FnMut(Said) + Send + 'static) -> Self {
        let kept = Kept { number: 0, film: None, deaths: 0, at: 0, rest: Vec::new() };
        let line = Arc::new(Line { host: Mutex::new(None), kept: Mutex::new(kept) });
        let own: Weak<Line> = Arc::downgrade(&line);
        let host = Host::start(program, move |heard| {
            let Some(own) = own.upgrade() else { return };
            match heard {
                Heard::Begun { again: false } => {}
                Heard::Begun { again: true } => own.again(&mut hear),
                Heard::Said(said) => {
                    let said: Said = said;
                    let mut k = locked(&own.kept);
                    match &said.say {
                        // Not of the one that was there before.
                        _ if said.film != k.number => {}
                        Say::Shown(s) => k.at = s.at,
                        Say::Playing { at, .. } | Say::Heard { at } => k.at = *at,
                        _ => {}
                    }
                    drop(k);
                    hear(said);
                }
                Heard::Lost(why) => {
                    let film = locked(&own.kept).number;
                    let error = Trouble {
                        code: "player_lost".into(),
                        message: format!("The video player does not run. {why}"),
                        fix: "Open the video once more. If that does not help, start Bhippi again."
                            .into(),
                    };
                    hear(Said { film, say: Say::Failed { error } });
                }
            }
        });
        *locked(&line.host) = Some(host);
        Self { line }
    }

    /// Never waits.
    pub fn ask(&self, ask: Ask) {
        locked(&self.line.kept).note(&ask);
        self.line.say(ask);
    }
}

impl Line {
    fn say(&self, ask: Ask) {
        if let Some(host) = &*locked(&self.host) {
            host.say(ask);
        }
    }

    /// It died and runs again.
    fn again(&self, hear: &mut impl FnMut(Said)) {
        let mut k = locked(&self.kept);
        let (number, at) = (k.number, k.at);
        let mut film = k.film.clone();
        k.deaths += u32::from(film.is_some());
        if k.deaths > 1 {
            (film, k.film) = (None, None);
        }
        let all = k.rest.clone();
        drop(k);
        all.into_iter().for_each(|a| self.say(a));
        if let Some((path, copies)) = film {
            // It does not play on by itself: that may be what killed it.
            hear(Said { film: number, say: Say::Playing { on: false, at } });
            self.say(Ask::Open { film: number, path, copies, at });
        } else {
            let error = Trouble {
                code: "player_died".into(),
                message: "This video stops the player.".into(),
                fix: "It may be damaged. Converting it to MP4 usually helps.".into(),
            };
            hear(Said { film: number, say: Say::Failed { error } });
        }
    }
}

impl Kept {
    fn note(&mut self, ask: &Ask) {
        match ask {
            Ask::Open { film, path, copies, at } => {
                (self.number, self.at, self.deaths) = (*film, *at, 0);
                self.film = Some((path.clone(), copies.clone()));
                // It belongs to the film before.
                self.rest.retain(|a| !matches!(a, Ask::Round { .. }));
            }
            Ask::Close | Ask::Quit => self.film = None,
            Ask::Seek { at, .. } => self.at = *at,
            Ask::Room { .. } | Ask::Volume { .. } | Ask::Speed { .. } | Ask::Round { .. } => {
                let same = |a: &Ask| std::mem::discriminant(a) == std::mem::discriminant(ask);
                self.rest.retain(|a| !same(a));
                self.rest.push(ask.clone());
            }
            Ask::Copied | Ask::Step { .. } | Ask::Play { .. } | Ask::Save { .. } => {}
        }
    }
}
