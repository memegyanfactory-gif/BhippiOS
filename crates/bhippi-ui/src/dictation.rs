//! Dictating into the chat composer, as pure logic (no GPUI): where spoken
//! words go in the text, the live waveform's levels, and what each way of
//! stopping does. The chat view draws it; the host's voice service feeds it.
//!
//! Words being recognised are a *ghost*: a range of the composer's text
//! shown in italic and muted, replaced by the next guess. Final words
//! replace the ghost and become ordinary text. Dictation inserts at the
//! caret and never touches what was typed.

use std::ops::Range;

/// What the host's voice service says while dictating into a composer.
#[derive(Debug, Clone, PartialEq)]
pub enum DictationUpdate {
    /// The mic is open for this composer.
    Listening,
    /// Input level, 0–1, about 50 times a second.
    Level(f32),
    /// Words heard so far (or a placeholder), replaced by the next update.
    Interim(String),
    /// A pause ended speech; the engine is turning it into text.
    Transcribing,
    /// Finished words: they replace the interim ones.
    Final(String),
    /// A short message under the composer ("Didn't hear anything.").
    Notice(String),
    /// Listening ended.
    Stopped,
    /// Dictation cannot run (voice input off, no engine): a hint with a
    /// link to Settings › Voice.
    Unavailable(String),
}

/// The composer's text, caret (a byte offset) and ghost range.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Draft {
    pub text: String,
    pub caret: usize,
    pub ghost: Option<Range<usize>>,
}

impl Draft {
    pub fn new(text: &str, caret: usize) -> Self {
        Self { text: text.into(), caret: clamp(text, caret), ghost: None }
    }

    /// The ghost's words, if any.
    pub fn ghost_text(&self) -> Option<&str> {
        self.ghost.as_ref().and_then(|g| self.text.get(g.clone()))
    }

    /// Shows `words` as the ghost: where the ghost was, else at the caret.
    /// Empty words just remove the ghost.
    pub fn interim(&self, words: &str) -> Self {
        let (base, at) = self.without_ghost();
        if words.trim().is_empty() {
            return base;
        }
        let (text, range) = insert_spaced(&base.text, at, words.trim());
        let caret = range.end;
        Self { text, caret, ghost: Some(range) }
    }

    /// Commits `words` in place of the ghost (or at the caret) as ordinary
    /// text; the caret goes after them, ready for the next words.
    pub fn commit(&self, words: &str) -> Self {
        let (base, at) = self.without_ghost();
        if words.trim().is_empty() {
            return base;
        }
        let (text, range) = insert_spaced(&base.text, at, words.trim());
        let caret = word_end(&text, &range);
        Self { text, caret, ghost: None }
    }

    /// Drops the ghost (Esc, or listening ended with words never finished).
    pub fn drop_ghost(&self) -> Self {
        self.without_ghost().0
    }

    /// Keeps the ghost's words as ordinary text (Enter sends what is shown),
    /// except the "Listening…" placeholder, which is dropped.
    pub fn keep_ghost(&self, placeholder: &str) -> Self {
        match self.ghost_text() {
            Some(words) if words.trim() != placeholder => {
                Self { text: self.text.clone(), caret: self.caret, ghost: None }
            }
            _ => self.drop_ghost(),
        }
    }

    /// The draft without its ghost, and where the ghost was (else the caret).
    fn without_ghost(&self) -> (Self, usize) {
        match self.ghost.clone().filter(|g| g.end <= self.text.len() && g.start <= g.end) {
            Some(ghost) => {
                let mut text = self.text.clone();
                text.replace_range(ghost.clone(), "");
                let removed = ghost.len();
                let caret = if self.caret >= ghost.end {
                    self.caret - removed
                } else {
                    self.caret.min(ghost.start)
                };
                (Self { text, caret, ghost: None }, ghost.start)
            }
            None => (Self { ghost: None, ..self.clone() }, clamp(&self.text, self.caret)),
        }
    }
}

/// Inserts `words` at `at`, with a space before when it would touch the
/// previous word and a space after when it would touch the next one.
/// Returns the text and the inserted range (spaces included).
fn insert_spaced(text: &str, at: usize, words: &str) -> (String, Range<usize>) {
    let at = clamp(text, at);
    let before = text[..at].chars().next_back();
    let after = text[at..].chars().next();
    let starts_with_punct = words.chars().next().is_some_and(|c| ",.;:!?)".contains(c));
    let mut piece = String::new();
    if before.is_some_and(|c| !c.is_whitespace()) && !starts_with_punct {
        piece.push(' ');
    }
    piece.push_str(words);
    if after.is_some_and(|c| !c.is_whitespace() && !",.;:!?)".contains(c)) {
        piece.push(' ');
    }
    let mut out = String::with_capacity(text.len() + piece.len());
    out.push_str(&text[..at]);
    out.push_str(&piece);
    out.push_str(&text[at..]);
    (out, at..at + piece.len())
}

/// The end of the words in an inserted range (before a trailing space).
fn word_end(text: &str, range: &Range<usize>) -> usize {
    let inserted = &text[range.clone()];
    range.start + inserted.trim_end().len()
}

/// `offset` moved back onto a char boundary inside `text`.
fn clamp(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// Where the ghost is after the user replaced `edited` with `inserted`
/// bytes: moved along when the edit was before it, unchanged after it,
/// and gone (its words kept as typed text) when the edit touched it.
pub fn shift_ghost(
    ghost: Option<Range<usize>>,
    edited: Range<usize>,
    inserted: usize,
) -> Option<Range<usize>> {
    let ghost = ghost?;
    if edited.end <= ghost.start && !(edited.is_empty() && edited.start == ghost.start) {
        let removed = edited.len();
        let shift = |p: usize| p - removed + inserted;
        Some(shift(ghost.start)..shift(ghost.end))
    } else if edited.start >= ghost.end && !(edited.is_empty() && edited.start == ghost.end) {
        Some(ghost)
    } else {
        None
    }
}

/// Bars in the composer's waveform.
pub const WAVE_BARS: usize = 12;
/// Below this level a bar is drawn as a dim dot (quiet).
pub const QUIET: f32 = 0.08;
/// Frames per second the waveform moves at.
pub const WAVE_FPS: u64 = 30;

/// The composer's live waveform: levels arrive about 50 times a second;
/// at each 30 fps tick the loudest since the last tick is eased into the
/// newest bar (fast up, slower down) and older bars move left.
#[derive(Debug, Clone, PartialEq)]
pub struct Waveform {
    peak: f32,
    level: f32,
    bars: [f32; WAVE_BARS],
}

impl Default for Waveform {
    fn default() -> Self {
        Self { peak: 0., level: 0., bars: [0.; WAVE_BARS] }
    }
}

impl Waveform {
    /// One level from the mic, 0–1 (anything else is clamped).
    pub fn feed(&mut self, level: f32) {
        let level = if level.is_finite() { level.clamp(0., 1.) } else { 0. };
        self.peak = self.peak.max(level);
    }

    /// One animation frame.
    pub fn tick(&mut self) {
        let target = std::mem::take(&mut self.peak);
        let rate = if target > self.level { 0.7 } else { 0.5 };
        self.level += (target - self.level) * rate;
        if self.level < 0.001 {
            self.level = 0.;
        }
        self.bars.rotate_left(1);
        self.bars[WAVE_BARS - 1] = self.level;
    }

    /// The bars, oldest first, 0–1.
    pub fn bars(&self) -> [f32; WAVE_BARS] {
        self.bars
    }

    /// Whether every bar is quiet (all dots).
    pub fn is_quiet(&self) -> bool {
        self.bars.iter().all(|b| *b < QUIET)
    }
}

/// A bar's height in pixels: a dot when quiet, else 4 px up to `max`.
pub fn bar_height(level: f32, max: f32) -> f32 {
    if level < QUIET { 2. } else { 4. + (level.clamp(0., 1.) - QUIET) / (1. - QUIET) * (max - 4.) }
}

/// The ways dictation into the composer stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationStop {
    /// The mic button again: the words spoken so far are finished first.
    Mic,
    /// Enter: what is shown is sent now; nothing more is written.
    Enter,
    /// Esc: the words being recognised are dropped; nothing more is written.
    Escape,
}

/// What a stop does: whether the service drops what it has not finished
/// (`cancel`), and what happens to the ghost now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StopPlan {
    pub cancel: bool,
    pub ghost: GhostFate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhostFate {
    /// Stays until the final words replace it.
    Wait,
    /// Becomes ordinary text.
    Keep,
    Drop,
}

impl DictationStop {
    pub fn plan(self) -> StopPlan {
        match self {
            Self::Mic => StopPlan { cancel: false, ghost: GhostFate::Wait },
            Self::Enter => StopPlan { cancel: true, ghost: GhostFate::Keep },
            Self::Escape => StopPlan { cancel: true, ghost: GhostFate::Drop },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACEHOLDER: &str = "Listening\u{2026}";

    #[test]
    fn interim_words_show_at_the_caret_and_are_replaced() {
        let d = Draft::new("", 0);
        let d = d.interim("And once");
        assert_eq!(d.text, "And once");
        assert_eq!(d.ghost_text(), Some("And once"));
        let d = d.interim("And once a person speaks");
        assert_eq!(d.text, "And once a person speaks");
        assert_eq!(d.ghost, Some(0..24));
        let d = d.commit("And once a person speaks,");
        assert_eq!(d.text, "And once a person speaks,");
        assert_eq!((d.ghost.clone(), d.caret), (None, 25));
        // The next stretch goes after it, spaced.
        let d = d.interim("it should");
        assert_eq!(d.text, "And once a person speaks, it should");
        assert_eq!(d.ghost_text(), Some(" it should"));
        let d = d.commit("it should show at least");
        assert_eq!(d.text, "And once a person speaks, it should show at least");
        assert_eq!(d.caret, d.text.len());
    }

    #[test]
    fn typed_text_is_never_lost() {
        // The caret in the middle of typed text.
        let d = Draft::new("Hello world", 5);
        let d = d.interim(PLACEHOLDER);
        assert_eq!(d.text, "Hello Listening\u{2026} world");
        let d = d.interim("big");
        assert_eq!(d.text, "Hello big world");
        let d = d.commit("big");
        assert_eq!((d.text.as_str(), d.caret), ("Hello big world", 9));
        let d = d.commit("red");
        assert_eq!(d.text, "Hello big red world");
        // Touching words get a space after too; punctuation is not spaced.
        let d = Draft::new("ab", 1).commit("x");
        assert_eq!(d.text, "a x b");
        let d = Draft::new("Done", 4).commit(", thanks");
        assert_eq!(d.text, "Done, thanks");
        // Nothing heard: the typed text comes back as it was.
        let d = Draft::new("Hello world", 5).interim("maybe").drop_ghost();
        assert_eq!((d.text.as_str(), d.caret), ("Hello world", 5));
        let d = Draft::new("Hello world", 5).interim("x").commit("");
        assert_eq!(d.text, "Hello world");
        // Multibyte text and an out-of-range caret.
        let d = Draft::new("héllo", 2).commit("x");
        assert!(d.text.starts_with('h') && d.text.contains('x'));
        let d = Draft::new("hi", 99).commit("there");
        assert_eq!(d.text, "hi there");
    }

    #[test]
    fn enter_keeps_words_but_not_the_placeholder() {
        let d = Draft::new("Note:", 5).interim("buy milk");
        assert_eq!(d.keep_ghost(PLACEHOLDER).text, "Note: buy milk");
        assert_eq!(d.keep_ghost(PLACEHOLDER).ghost, None);
        let d = Draft::new("Note:", 5).interim(PLACEHOLDER);
        assert_eq!(d.keep_ghost(PLACEHOLDER).text, "Note:");
    }

    #[test]
    fn edits_move_the_ghost_or_end_it() {
        let ghost = Some(10..15);
        // Typed before it: it moves along.
        assert_eq!(shift_ghost(ghost.clone(), 2..2, 3), Some(13..18));
        assert_eq!(shift_ghost(ghost.clone(), 0..4, 1), Some(7..12));
        // After it: unchanged.
        assert_eq!(shift_ghost(ghost.clone(), 20..20, 1), Some(10..15));
        // Touching or inside it: its words become typed text.
        assert_eq!(shift_ghost(ghost.clone(), 12..13, 0), None);
        assert_eq!(shift_ghost(ghost.clone(), 15..15, 1), None);
        assert_eq!(shift_ghost(ghost, 10..10, 1), None);
        assert_eq!(shift_ghost(None, 0..0, 1), None);
    }

    #[test]
    fn the_waveform_eases_and_rests_as_dots() {
        let mut wave = Waveform::default();
        assert!(wave.is_quiet());
        // Many levels between ticks: the loudest counts.
        wave.feed(0.2);
        wave.feed(0.9);
        wave.feed(0.1);
        wave.tick();
        let first = wave.bars()[WAVE_BARS - 1];
        assert!((first - 0.63).abs() < 1e-4, "eases up: {first}");
        wave.feed(0.9);
        wave.tick();
        assert!(wave.bars()[WAVE_BARS - 1] > first, "keeps rising");
        assert_eq!(wave.bars()[WAVE_BARS - 2], first, "older bars move left");
        // Silence: it falls slowly, then rests.
        wave.tick();
        let falling = wave.bars()[WAVE_BARS - 1];
        assert!(falling > 0.3 && falling < wave.bars()[WAVE_BARS - 2]);
        for _ in 0..60 {
            wave.tick();
        }
        assert!(wave.is_quiet());
        assert_eq!(wave.bars()[WAVE_BARS - 1], 0.);
        // Bad input is clamped.
        wave.feed(f32::NAN);
        wave.feed(7.);
        wave.tick();
        assert!(wave.bars()[WAVE_BARS - 1] <= 1.);
        // Heights: dots when quiet, then up to the maximum.
        assert_eq!(bar_height(0.01, 16.), 2.);
        assert_eq!(bar_height(QUIET, 16.), 4.);
        assert_eq!(bar_height(1., 16.), 16.);
    }

    #[test]
    fn each_stop_does_what_it_says() {
        assert_eq!(DictationStop::Mic.plan(), StopPlan { cancel: false, ghost: GhostFate::Wait });
        assert_eq!(DictationStop::Enter.plan(), StopPlan { cancel: true, ghost: GhostFate::Keep });
        assert_eq!(DictationStop::Escape.plan(), StopPlan { cancel: true, ghost: GhostFate::Drop });
    }
}
