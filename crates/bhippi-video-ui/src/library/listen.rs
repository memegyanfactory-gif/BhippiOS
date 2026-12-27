//! A sound from the shelf is played, to hear what it is.

use std::path::{Path, PathBuf};

use bhippi_film::talk::{Ask, Say};
use gpui::{Context, Task};

use super::{Library, LibraryEvent};
use crate::loud;
use crate::stage::Stage;

pub struct Listen {
    path: PathBuf,
    stage: Stage,
    /// Where it is, in ticks.
    at: i64,
    plays: bool,
    /// From here on as soon as it is open.
    begins: bool,
    _hears: Task<()>,
}

impl Library {
    /// Plays this sound, or stops it.
    pub(super) fn listen(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Some(l) = self.listens.as_ref().filter(|l| l.path == path) {
            l.stage.ask(Ask::Play { on: !l.plays });
            if !l.plays {
                cx.emit(LibraryEvent::Listens);
            }
            return;
        }
        cx.emit(LibraryEvent::Listens);
        // The old one goes first: its player is taken over.
        self.listens = None;
        let (stage, rings) = Stage::take();
        stage.open(path, Some(self.copies.clone()), 0);
        stage.ask(Ask::Volume { volume: loud::volume() });
        let hears = cx.spawn(async move |this, cx| {
            while rings.recv().await.is_ok() {
                if this.update(cx, Self::hear_sound).is_err() {
                    return;
                }
            }
        });
        let path = path.to_path_buf();
        self.listens =
            Some(Listen { path, stage, at: 0, plays: false, begins: true, _hears: hears });
        cx.notify();
    }

    fn hear_sound(&mut self, cx: &mut Context<Self>) {
        let Some(l) = &mut self.listens else { return };
        for say in l.stage.news().words {
            match say {
                Say::Opened { .. } if std::mem::take(&mut l.begins) => {
                    l.stage.ask(Ask::Play { on: true });
                }
                Say::Playing { on, at } => (l.plays, l.at) = (on, at),
                Say::Heard { at, .. } => l.at = at,
                Say::Failed { error } => {
                    self.listens = None;
                    cx.emit(LibraryEvent::Say(error.message.into()));
                    break;
                }
                _ => {}
            }
        }
        cx.notify();
    }

    /// The video plays now, or the shelf was closed.
    pub fn be_quiet(&mut self, cx: &mut Context<Self>) {
        if self.listens.take().is_some() {
            cx.notify();
        }
    }

    /// Whether this one is heard now, and how far it is.
    pub(super) fn heard(&self, path: &Path) -> Option<(bool, i64)> {
        let l = self.listens.as_ref().filter(|l| l.path == path)?;
        Some((l.plays || l.begins, l.at))
    }
}
