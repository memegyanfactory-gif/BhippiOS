//! A player in a process of its own. When a film kills it, it is started
//! again and stands where it was; a film that does so twice is not opened a
//! third time.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crate::host::{Heard, Host, Program, Word};
use crate::talk::{Ask, Say, Trouble};

pub struct Remote {
    line: Arc<Line>,
}

struct Line {
    host: Mutex<Option<Host<Ask>>>,
    kept: Mutex<Kept>,
}

/// What it has to be told when it starts again.
struct Kept {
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
    pub fn start(program: Program, mut hear: impl FnMut(Say) + Send + 'static) -> Self {
        let kept = Kept { film: None, deaths: 0, at: 0, rest: Vec::new() };
        let line = Arc::new(Line { host: Mutex::new(None), kept: Mutex::new(kept) });
        let own: Weak<Line> = Arc::downgrade(&line);
        let host = Host::start(program, move |heard| {
            let Some(own) = own.upgrade() else { return };
            match heard {
                Heard::Begun { again: false } => {}
                Heard::Begun { again: true } => own.again(&mut hear),
                Heard::Said(say) => {
                    let mut k = locked(&own.kept);
                    match &say {
                        Say::Shown(s) => k.at = s.at,
                        Say::Playing { at, .. } => k.at = *at,
                        _ => {}
                    }
                    drop(k);
                    hear(say);
                }
                Heard::Lost(why) => hear(Say::Failed {
                    error: Trouble {
                        code: "player_lost".into(),
                        message: format!("The video player does not run. {why}"),
                        fix: "Open the video once more. If that does not help, start Bhippi again."
                            .into(),
                    },
                }),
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
    fn again(&self, hear: &mut impl FnMut(Say)) {
        let mut k = locked(&self.kept);
        let at = k.at;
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
            hear(Say::Playing { on: false, at });
            self.say(Ask::Open { path, copies, at });
        } else {
            hear(Say::Failed {
                error: Trouble {
                    code: "player_died".into(),
                    message: "This video stops the player.".into(),
                    fix: "It may be damaged. Converting it to MP4 usually helps.".into(),
                },
            });
        }
    }
}

impl Kept {
    fn note(&mut self, ask: &Ask) {
        match ask {
            Ask::Open { path, copies, at } => {
                (self.film, self.at, self.deaths) = (Some((path.clone(), copies.clone())), *at, 0);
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
            Ask::Copied | Ask::Step { .. } | Ask::Play { .. } => {}
        }
    }
}
