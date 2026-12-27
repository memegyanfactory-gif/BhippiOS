//! The sound of a file from any place on, read from the file itself: for as
//! long as its copy is not ready.

use std::path::{Path, PathBuf};

use super::{Line, Packets, RATE, Stereo, open};
use crate::ticks::{self, SECOND};

/// A decoder needs a little of what came before to be right.
const WARM: i64 = SECOND / 5;
/// Backwards it is read in steps of this length.
const BACK: i64 = SECOND;
/// So many samples are kept, and that is also how far it reads on instead of
/// going there.
const KEEP: usize = 4 * RATE as usize;

pub struct Live {
    path: PathBuf,
    from: Option<Box<dyn Packets>>,
    tried: bool,
    line: Line,
    /// The samples of the line that are kept begin with this one.
    first: i64,
    /// What went wrong or ended: no more comes.
    over: bool,
    raw: Vec<f32>,
}

impl Live {
    /// Opens the file only when something is read.
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            from: None,
            tried: false,
            line: Line::default(),
            first: 0,
            over: false,
            raw: Vec::new(),
        }
    }

    /// Opens it now, so that the first sound comes at once.
    pub fn prepare(&mut self) {
        if !self.tried {
            self.tried = true;
            self.from = open(&self.path).ok();
            self.over = self.from.is_none();
        }
    }

    /// Whether there is any sound to be had from it.
    pub fn is_open(&mut self) -> bool {
        self.prepare();
        self.from.is_some()
    }

    /// Fills `out` from this sample on; quiet where there is nothing.
    pub fn read(&mut self, from: i64, out: &mut [Stereo]) {
        self.prepare();
        out.fill([0.0; 2]);
        let to = from + out.len() as i64;
        if to <= 0 || self.from.is_none() {
            return;
        }
        let need = from.max(0);
        if need < self.first || need > self.end() + KEEP as i64 {
            // Backwards: the pieces before it will be wanted next.
            let back = if need < self.first { BACK } else { 0 };
            self.go((ticks::of(need, RATE) - back).max(0));
        }
        while self.end() < to && !self.over {
            self.more();
        }
        let (a, b) = (from.max(self.first), to.min(self.end()));
        if a < b {
            let held = &self.line.out[(a - self.first) as usize..(b - self.first) as usize];
            out[(a - from) as usize..][..held.len()].copy_from_slice(held);
        }
        if self.line.out.len() > KEEP * 2 {
            let old = self.line.out.len() - KEEP;
            self.line.out.drain(..old);
            self.first += old as i64;
        }
    }

    fn end(&self) -> i64 {
        self.first + self.line.out.len() as i64
    }

    fn go(&mut self, at: i64) {
        // Whole hundredths are whole samples at every usual rate.
        let at = at / (SECOND / 100) * (SECOND / 100);
        let went = self.from.as_mut().is_some_and(|f| f.go((at - WARM).max(0)).is_some());
        self.line = Line { begin: at, ..Line::default() };
        self.first = ticks::to(at, RATE);
        self.over = !went;
    }

    fn more(&mut self) {
        match self.from.as_mut().and_then(|f| f.next(&mut self.raw)) {
            Some(p) => self.line.push(&self.raw, &p),
            None => {
                self.line.finish();
                self.over = true;
            }
        }
    }
}
