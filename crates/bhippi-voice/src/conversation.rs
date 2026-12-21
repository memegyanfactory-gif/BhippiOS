//! The pure rules of a spoken conversation with the Orchestrator, kept
//! apart from devices and threads so each one is tested on its own:
//!
//! - [`PreRoll`]: the last moments of audio, replayed into a turn that
//!   starts late (the user talked over a reply), so its first words are kept.
//! - [`after_wake_word`]: "Chamunda, open the browser" in one breath: the
//!   words after the wake word start the turn.
//! - [`Endpointer`]: when the user's turn is over. A pause ends it only
//!   after an adaptive gap (longer when the words so far sound unfinished),
//!   never mid-speech; nobody speaking for a while ends listening; a very
//!   long turn is cut.
//! - [`EchoGuard`]: whether the mic hears the user or Bhippi's own voice
//!   coming back from the speakers, and when talking over a reply is a real
//!   interruption (barge-in).
//! - [`SentenceChunker`]: a reply streaming in, cut into speakable
//!   sentences as soon as each one is complete (markdown and code left out).
//! - [`Nudger`]: Bhippi's gentle chime-ins, at most once per turn.

use std::collections::VecDeque;

use crate::wake::{WakeMatcher, words};

/// One frame of audio, in milliseconds.
pub const FRAME_MS: u32 = 20;

/// The audio kept before a turn starts.
pub const PREROLL_MS: u32 = 1_500;

// ── Pre-roll ───────────────────────────────────────────────────────────────────────────

/// A rolling buffer of the newest frames.
#[derive(Debug, Clone)]
pub struct PreRoll {
    frames: VecDeque<Vec<f32>>,
    cap: usize,
}

impl PreRoll {
    pub fn new(ms: u32) -> Self {
        let cap = (ms / FRAME_MS).max(1) as usize;
        Self { frames: VecDeque::with_capacity(cap), cap }
    }

    pub fn push(&mut self, frame: &[f32]) {
        if self.frames.len() == self.cap {
            // Reuse the oldest frame's buffer.
            if let Some(mut old) = self.frames.pop_front() {
                old.clear();
                old.extend_from_slice(frame);
                self.frames.push_back(old);
                return;
            }
        }
        self.frames.push_back(frame.to_vec());
    }

    /// How much audio is kept, in milliseconds.
    pub fn len_ms(&self) -> u32 {
        self.frames.len() as u32 * FRAME_MS
    }

    /// The newest `ms` of audio, oldest first; the buffer is emptied.
    pub fn take_last(&mut self, ms: u32) -> Vec<Vec<f32>> {
        let n = ((ms / FRAME_MS) as usize).min(self.frames.len());
        let skip = self.frames.len() - n;
        let out = self.frames.drain(..).skip(skip).collect();
        self.frames.clear();
        out
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }
}

// ── The wake word inside a sentence ──────────────────────────────────────────────────────

/// When `text` opens with the wake word (within its first three words),
/// the words after it ("Chamunda, open the browser" → "Open the browser"),
/// possibly empty. `None` when the wake word is not at the start.
pub fn after_wake_word(text: &str, matcher: &WakeMatcher) -> Option<String> {
    let (score, start, len) = matcher.best_match(text)?;
    if score < matcher.threshold() || start > 2 {
        return None;
    }
    // The original tokens (casing and punctuation kept), lined up with `words`.
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|t| t.chars().any(|c| c.is_ascii_alphanumeric()))
        .collect();
    let rest = tokens.get(start + len..).unwrap_or_default().join(" ");
    let rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric()).trim();
    let mut chars = rest.chars();
    Some(match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    })
}

/// The wake word at the start of a turn's words (the pre-roll or a
/// recogniser that heard it again) is dropped: "Chamunda what time is it" →
/// "What time is it". Other text is kept as it is.
pub fn strip_wake_word(text: &str, matcher: &WakeMatcher) -> String {
    after_wake_word(text, matcher).unwrap_or_else(|| text.trim().to_string())
}

/// "Stop", "wait", "hold on": said while Bhippi talks, it only stops it;
/// nothing is sent.
pub fn is_stop_command(text: &str) -> bool {
    let words = words(text);
    if words.is_empty() || words.len() > 4 {
        return false;
    }
    const TRIGGERS: [&str; 7] = ["stop", "wait", "hold", "shh", "shush", "pause", "quiet"];
    const ALSO: [&str; 14] = [
        "on", "please", "ok", "okay", "sec", "second", "a", "it", "talking", "hang", "be", "just",
        "bhippi", "now",
    ];
    words.iter().any(|w| TRIGGERS.contains(&w.as_str()))
        && words.iter().all(|w| TRIGGERS.contains(&w.as_str()) || ALSO.contains(&w.as_str()))
}

/// Bhippi's own words heard back at the start of what the user said (the
/// speakers' echo just before an interruption): dropped when at least two
/// words in a row match what was being spoken.
pub fn remove_echo(heard: &str, spoken: &str) -> String {
    let heard_tokens: Vec<&str> = heard.split_whitespace().collect();
    let heard_words: Vec<String> = heard_tokens.iter().map(|t| norm(t)).collect();
    let spoken_words: Vec<String> = spoken.split_whitespace().map(norm).collect();
    let contains =
        |seq: &[String]| !seq.is_empty() && spoken_words.windows(seq.len()).any(|w| w == seq);
    let mut drop = 0;
    for k in (2..=heard_words.len()).rev() {
        if contains(&heard_words[..k]) {
            drop = k;
            break;
        }
    }
    heard_tokens[drop..].join(" ")
}

fn norm(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

// ── Endpointing ─────────────────────────────────────────────────────────────────────────

/// How patient listening is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndpointConfig {
    /// The pause that ends a turn.
    pub gap_ms: u32,
    /// The pause that ends a turn whose words sound unfinished.
    pub unfinished_gap_ms: u32,
    /// Listening stops when nobody speaks for this long.
    pub idle_cap_ms: u32,
    /// A turn is cut at this length.
    pub max_turn_ms: u32,
}

/// A finished sentence ends the turn after 0.8 s (owner, 2026-12-21: a
/// realtime feel; it was 1.6 s). Unfinished words still get 0.9 s more.
pub const DEFAULT_GAP_MS: u32 = 800;
pub const DEFAULT_UNFINISHED_GAP_MS: u32 = DEFAULT_GAP_MS + 900;
pub const DEFAULT_IDLE_CAP_MS: u32 = 12_000;
pub const MAX_TURN_MS: u32 = 90_000;

impl Default for EndpointConfig {
    fn default() -> Self {
        Self {
            gap_ms: DEFAULT_GAP_MS,
            unfinished_gap_ms: DEFAULT_UNFINISHED_GAP_MS,
            idle_cap_ms: DEFAULT_IDLE_CAP_MS,
            max_turn_ms: MAX_TURN_MS,
        }
    }
}

impl EndpointConfig {
    /// From the settings: the gap (the unfinished one follows it, 0.9 s
    /// longer) and the idle cap in seconds.
    pub fn new(gap_ms: u32, idle_cap_s: u32) -> Self {
        Self {
            gap_ms,
            unfinished_gap_ms: gap_ms + 900,
            idle_cap_ms: idle_cap_s * 1000,
            max_turn_ms: MAX_TURN_MS,
        }
    }
}

/// Words that leave a thought hanging.
const UNFINISHED: [&str; 22] = [
    "and", "so", "um", "umm", "uh", "uhh", "er", "erm", "hmm", "like", "but", "or", "because",
    "then", "the", "a", "an", "to", "with", "of", "if", "that",
];

/// Whether `text` sounds like the speaker has more to say: it ends on a
/// filler or joining word, a comma or dash, an ellipsis, or (for engines
/// that punctuate) without a sentence end.
pub fn looks_unfinished(text: &str, punctuated: bool) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    if text.ends_with("...") || text.ends_with('\u{2026}') {
        return true;
    }
    if text.ends_with([',', '-', '\u{2014}', ':', ';']) {
        return true;
    }
    if let Some(last) = text.split_whitespace().last() {
        let last = norm(last);
        if UNFINISHED.contains(&last.as_str()) {
            return true;
        }
    }
    punctuated && !text.ends_with(['.', '!', '?'])
}

/// Why a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// The user paused long enough: their turn is over.
    EndOfTurn,
    /// Nobody spoke: stop listening.
    Idle,
    /// The turn ran too long: take what was said.
    TooLong,
}

/// Decides when one turn is over, frame by frame.
#[derive(Debug, Clone)]
pub struct Endpointer {
    config: EndpointConfig,
    /// The engine punctuates (Deepgram, Whisper; not Windows' dictation).
    punctuated: bool,
    elapsed_ms: u32,
    silence_ms: u32,
    speech_ms: u32,
    heard: bool,
    text: String,
}

impl Endpointer {
    pub fn new(config: EndpointConfig, punctuated: bool) -> Self {
        Self {
            config,
            punctuated,
            elapsed_ms: 0,
            silence_ms: 0,
            speech_ms: 0,
            heard: false,
            text: String::new(),
        }
    }

    /// The words of the turn so far (what the gap is judged on).
    pub fn set_text(&mut self, text: &str) {
        if self.text != text {
            self.text = text.trim().to_string();
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// New words arrived from a live recogniser: someone is speaking.
    pub fn words_arrived(&mut self) {
        self.heard = true;
        self.silence_ms = 0;
    }

    /// What was heard turned out to be noise (no words): it does not count
    /// as someone speaking; the idle clock keeps running from the start.
    pub fn discard_noise(&mut self) {
        self.heard = false;
        self.silence_ms = 0;
        self.speech_ms = 0;
        self.text.clear();
    }

    pub fn heard(&self) -> bool {
        self.heard
    }

    pub fn elapsed_ms(&self) -> u32 {
        self.elapsed_ms
    }

    pub fn silence_ms(&self) -> u32 {
        self.silence_ms
    }

    pub fn speech_ms(&self) -> u32 {
        self.speech_ms
    }

    /// The pause that ends this turn now.
    pub fn gap_ms(&self) -> u32 {
        if looks_unfinished(&self.text, self.punctuated) {
            self.config.unfinished_gap_ms.max(self.config.gap_ms)
        } else {
            self.config.gap_ms
        }
    }

    /// One 20 ms frame: `speech` when the user's voice is in it.
    pub fn frame(&mut self, speech: bool) -> Option<Endpoint> {
        self.elapsed_ms += FRAME_MS;
        if speech {
            self.heard = true;
            self.silence_ms = 0;
            self.speech_ms += FRAME_MS;
        } else {
            self.silence_ms += FRAME_MS;
        }
        if self.heard && self.elapsed_ms >= self.config.max_turn_ms {
            return Some(Endpoint::TooLong);
        }
        if !self.heard && self.elapsed_ms >= self.config.idle_cap_ms {
            return Some(Endpoint::Idle);
        }
        (self.heard && !speech && self.silence_ms >= self.gap_ms()).then_some(Endpoint::EndOfTurn)
    }
}

// ── Echo and barge-in ──────────────────────────────────────────────────────────────────

/// Whether Bhippi's voice can come back into the mic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EchoPath {
    /// Headphones or a headset (or echo cancellation): the mic never hears
    /// the reply.
    Safe,
    /// Speakers in the room: it may.
    Open,
}

/// Output devices that keep the sound at the ears.
pub fn is_headphones(output: &str) -> bool {
    let name = output.to_lowercase();
    [
        "headphone",
        "headset",
        "earphone",
        "earbud",
        "buds",
        "airpods",
        "hands-free",
        "handsfree",
        "in-ear",
        "earpiece",
    ]
    .iter()
    .any(|w| name.contains(w))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EchoConfig {
    /// Speech this long over a reply interrupts it.
    pub min_speech_ms: u32,
    /// A frame is loud this far above the noise floor, in dB.
    pub margin_db: f32,
    /// Extra margin while a reply plays on open speakers.
    pub playback_margin_db: f32,
    /// The user must be this much louder than the expected echo.
    pub echo_headroom_db: f32,
    /// Never speech below this level, in dBFS.
    pub floor_min_db: f32,
    /// Quiet frames allowed inside a run of speech.
    pub max_gap_frames: u32,
    /// Of the run, this much must be a voice (pitched, see
    /// [`crate::dsp::voicing`]): a door, a cough or typing is loud but not
    /// voiced, and does not interrupt.
    pub min_voiced_ms: u32,
}

impl Default for EchoConfig {
    fn default() -> Self {
        Self {
            min_speech_ms: 250,
            margin_db: 10.,
            playback_margin_db: 8.,
            echo_headroom_db: 6.,
            floor_min_db: -50.,
            max_gap_frames: 2,
            min_voiced_ms: 120,
        }
    }
}

/// Playback quieter than this is not heard back.
const AUDIBLE_DB: f32 = -50.;

/// Tells the user's voice from Bhippi's echo, and counts real speech over
/// a reply until it is an interruption.
#[derive(Debug, Clone)]
pub struct EchoGuard {
    config: EchoConfig,
    /// How loud the echo is at the mic relative to the reply's own level,
    /// in dB, learned while the reply plays and the user is quiet. It
    /// starts high (assume a loud echo) and settles to the room's.
    coupling_db: f32,
    run_ms: u32,
    voiced_ms: u32,
    gap: u32,
}

impl Default for EchoGuard {
    fn default() -> Self {
        Self::new(EchoConfig::default())
    }
}

impl EchoGuard {
    pub const START_COUPLING_DB: f32 = -3.;

    pub fn new(config: EchoConfig) -> Self {
        Self { config, coupling_db: Self::START_COUPLING_DB, run_ms: 0, voiced_ms: 0, gap: 0 }
    }

    pub fn coupling_db(&self) -> f32 {
        self.coupling_db
    }

    /// Forgets the run in progress (the learned echo level stays).
    pub fn reset(&mut self) {
        self.run_ms = 0;
        self.voiced_ms = 0;
        self.gap = 0;
    }

    /// Whether one frame at `mic_db` holds the user's voice, given the
    /// noise floor and what is playing (`playback_db`: the reply's recent
    /// loudest level, `None` when nothing plays). Learns the echo level from
    /// frames that are not speech.
    pub fn is_speech(
        &mut self,
        mic_db: f32,
        floor_db: f32,
        playback_db: Option<f32>,
        path: EchoPath,
    ) -> bool {
        let base = (floor_db + self.config.margin_db).max(self.config.floor_min_db);
        let playing = playback_db.filter(|db| *db > AUDIBLE_DB && path == EchoPath::Open);
        let Some(play) = playing else { return mic_db > base };
        let echo = play + self.coupling_db;
        let speech = mic_db > base + self.config.playback_margin_db
            && mic_db > echo + self.config.echo_headroom_db;
        if !speech {
            // The mic's level is (mostly) the echo: follow it, up quickly,
            // down slowly.
            let diff = (mic_db - play).clamp(-60., 12.);
            let rate = if diff > self.coupling_db { 0.2 } else { 0.03 };
            self.coupling_db += (diff - self.coupling_db) * rate;
        }
        speech
    }

    /// One frame while a reply plays (or Bhippi is thinking): `true` once
    /// the user has spoken long enough to interrupt. `voiced`: the frame
    /// has a voice's pitch.
    pub fn frame(
        &mut self,
        mic_db: f32,
        floor_db: f32,
        playback_db: Option<f32>,
        path: EchoPath,
        voiced: bool,
    ) -> bool {
        if self.is_speech(mic_db, floor_db, playback_db, path) {
            self.run_ms += FRAME_MS;
            if voiced {
                self.voiced_ms += FRAME_MS;
            }
            self.gap = 0;
        } else if self.run_ms > 0 {
            self.gap += 1;
            if self.gap > self.config.max_gap_frames {
                self.reset();
            }
        }
        self.run_ms >= self.config.min_speech_ms && self.voiced_ms >= self.config.min_voiced_ms
    }
}

/// The reply's level as the mic would hear it: the loudest of the last
/// few frames (the echo arrives a little after the sound is played).
#[derive(Debug, Clone)]
pub struct Envelope {
    recent: VecDeque<f32>,
    span: usize,
}

impl Envelope {
    pub fn new(ms: u32) -> Self {
        let span = (ms / FRAME_MS).max(1) as usize;
        Self { recent: VecDeque::with_capacity(span), span }
    }

    /// Adds this frame's playback level (`None`: silent); the envelope.
    pub fn push(&mut self, db: Option<f32>) -> Option<f32> {
        if self.recent.len() == self.span {
            self.recent.pop_front();
        }
        self.recent.push_back(db.unwrap_or(-120.));
        let loudest = self.recent.iter().copied().fold(f32::MIN, f32::max);
        (loudest > -120.).then_some(loudest)
    }
}

// ── Sentences for speech ───────────────────────────────────────────────────────────────

/// What is said in place of a code block.
pub const CODE_LINE: &str = "Here's the code.";
/// What is said when a reply is too long to read out.
pub const REST_IN_CHAT: &str = "The rest is in the chat.";

/// Cuts a reply into sentences to speak while it is still being written.
/// Feed it the whole text so far each time; it returns only what is new.
#[derive(Debug, Clone)]
pub struct SentenceChunker {
    /// Bytes of the text whose lines are finished.
    done: usize,
    in_code: bool,
    /// Sentences already given from the unfinished line.
    line_given: usize,
    spoken_chars: usize,
    max_chars: usize,
    capped: bool,
}

impl Default for SentenceChunker {
    fn default() -> Self {
        Self::new(1_200)
    }
}

impl SentenceChunker {
    pub fn new(max_chars: usize) -> Self {
        Self { done: 0, in_code: false, line_given: 0, spoken_chars: 0, max_chars, capped: false }
    }

    /// The reply so far: the sentences completed since the last call.
    pub fn push(&mut self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.done > text.len() || !text.is_char_boundary(self.done) {
            // The text was replaced, not extended: start over on it.
            *self = Self::new(self.max_chars);
        }
        while let Some(end) = text[self.done..].find('\n') {
            let line = &text[self.done..self.done + end];
            let skip = std::mem::take(&mut self.line_given);
            self.line(line, true, skip, &mut out);
            self.done += end + 1;
        }
        let partial = &text[self.done..];
        let skip = self.line_given;
        let before = out.len();
        self.line(partial, false, skip, &mut out);
        self.line_given = skip + (out.len() - before);
        self.cap(out)
    }

    /// The reply is complete: whatever is left.
    pub fn finish(&mut self, text: &str) -> Vec<String> {
        let mut out = self.push(text);
        if self.done < text.len() {
            let partial = &text[self.done..];
            let skip = std::mem::take(&mut self.line_given);
            let mut rest = Vec::new();
            self.line(partial, true, skip, &mut rest);
            self.done = text.len();
            out.extend(self.cap(rest));
        }
        out
    }

    fn cap(&mut self, sentences: Vec<String>) -> Vec<String> {
        let mut out = Vec::new();
        for s in sentences {
            if self.capped {
                break;
            }
            if self.spoken_chars > 0 && self.spoken_chars + s.len() > self.max_chars {
                self.capped = true;
                out.push(REST_IN_CHAT.to_string());
                break;
            }
            self.spoken_chars += s.len();
            out.push(s);
        }
        out
    }

    /// One line: `complete` when its end is known (the last piece is a
    /// sentence too). The first `skip` sentences were already given.
    fn line(&mut self, line: &str, complete: bool, skip: usize, out: &mut Vec<String>) {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if complete {
                self.in_code = !self.in_code;
                // An opening fence seen unfinished was announced already.
                if self.in_code && skip == 0 {
                    out.push(CODE_LINE.to_string());
                }
            } else if !self.in_code && skip == 0 {
                // An opening fence still being written: say it once now.
                out.push(CODE_LINE.to_string());
            }
            return;
        }
        if self.in_code || trimmed.is_empty() || trimmed.starts_with('|') {
            return;
        }
        let plain = plain_line(trimmed);
        let mut sentences = split_sentences(&plain);
        if !complete {
            // The last piece is still being written.
            sentences.pop();
        }
        out.extend(
            sentences.into_iter().skip(skip).filter(|s| s.chars().any(char::is_alphanumeric)),
        );
    }
}

/// A markdown line as words: list marks, headings, quotes, emphasis and
/// links dropped.
fn plain_line(line: &str) -> String {
    let line = line.trim_start_matches(['#', '>', ' ']);
    let line = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")).unwrap_or(line);
    // "1. " numbered lists.
    let line = match line.split_once(". ") {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => line,
    };
    crate::tts::strip_inline(line.trim())
}

const ABBREVIATIONS: [&str; 8] = ["e.g.", "i.e.", "mr.", "mrs.", "dr.", "vs.", "etc.", "approx."];

/// Sentences in one line: cut after `.`, `!` or `?` followed by a space
/// (not decimals or common abbreviations). The last piece may have no end.
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (i, &(at, c)) in chars.iter().enumerate() {
        if !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let next = chars.get(i + 1).map(|&(_, n)| n);
        if !next.is_some_and(char::is_whitespace) {
            continue;
        }
        let end = at + c.len_utf8();
        let piece = &text[start..end];
        let last_word = piece.split_whitespace().last().unwrap_or("").to_lowercase();
        if ABBREVIATIONS.contains(&last_word.as_str()) {
            continue;
        }
        let s = piece.trim();
        if !s.is_empty() {
            out.push(s.to_string());
        }
        start = end;
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

/// Whether a reply ends by asking the user something.
pub fn asks_question(reply: &str) -> bool {
    reply.trim_end().trim_end_matches(['"', '\'', ')', '*', '_']).ends_with('?')
}

// ── Chiming in ──────────────────────────────────────────────────────────────────────────

/// Said when the user has been talking a long while and pauses.
pub const NUDGE_LONG: &str = "Want me to go ahead?";
/// Said when Bhippi asked something and the user is quiet.
pub const NUDGE_QUIET: &str = "Take your time.";
/// Said (and shown) when listening stops because nobody spoke.
pub fn idle_goodbye(wake_word: &str) -> String {
    format!("I'll be here. Say {wake_word} when you're ready.")
}

/// When Bhippi may gently chime in during the user's turn: at most once
/// per turn, and only with the setting on.
#[derive(Debug, Clone, Default)]
pub struct Nudger {
    pub enabled: bool,
    /// The last reply asked the user something.
    asked: bool,
    nudged: bool,
}

/// A long turn: past this, a pause may bring "Want me to go ahead?".
pub const LONG_TURN_MS: u32 = 60_000;
/// The pause that is enough for that.
pub const LONG_TURN_PAUSE_MS: u32 = 500;
/// Quiet this long after a question brings "Take your time.".
pub const QUIET_AFTER_QUESTION_MS: u32 = 6_000;

impl Nudger {
    pub fn new(enabled: bool) -> Self {
        Self { enabled, asked: false, nudged: false }
    }

    /// A new turn starts; `asked`: Bhippi's last reply was a question.
    pub fn new_turn(&mut self, asked: bool) {
        self.asked = asked;
        self.nudged = false;
    }

    /// What to say now, if anything.
    pub fn check(&mut self, turn: &Endpointer) -> Option<&'static str> {
        if !self.enabled || self.nudged {
            return None;
        }
        let say = if turn.heard() {
            (turn.elapsed_ms() >= LONG_TURN_MS && turn.silence_ms() >= LONG_TURN_PAUSE_MS)
                .then_some(NUDGE_LONG)
        } else {
            (self.asked && turn.elapsed_ms() >= QUIET_AFTER_QUESTION_MS).then_some(NUDGE_QUIET)
        };
        if say.is_some() {
            self.nudged = true;
        }
        say
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wake::WakeMatcher;

    // ── Pre-roll and the wake word ──

    #[test]
    fn the_pre_roll_keeps_the_newest_audio() {
        let mut roll = PreRoll::new(100); // 5 frames
        for i in 0..8 {
            roll.push(&[i as f32; 4]);
        }
        assert_eq!(roll.len_ms(), 100);
        let last = roll.take_last(60);
        assert_eq!(last.iter().map(|f| f[0]).collect::<Vec<_>>(), [5., 6., 7.]);
        assert_eq!(roll.len_ms(), 0, "taking empties it");
        roll.push(&[1.; 4]);
        assert_eq!(roll.take_last(10_000).len(), 1, "never more than it holds");
        assert_eq!(PreRoll::new(PREROLL_MS).cap, 75);
    }

    #[test]
    fn words_after_the_wake_word_start_the_turn() {
        let m = WakeMatcher::default();
        assert_eq!(
            after_wake_word("Chamunda, open the browser.", &m).as_deref(),
            Some("Open the browser.")
        );
        assert_eq!(
            after_wake_word("Hey Chamunda what's the time", &m).as_deref(),
            Some("What's the time")
        );
        assert_eq!(after_wake_word("Jamunda", &m).as_deref(), Some(""));
        assert_eq!(
            after_wake_word("cha munda make a project", &m).as_deref(),
            Some("Make a project")
        );
        // Not at the start: not a wake.
        assert_eq!(after_wake_word("please tell the team that Chamunda is the name", &m), None);
        assert_eq!(after_wake_word("open the browser", &m), None);
        // Stripping keeps other text as it is.
        assert_eq!(strip_wake_word("Chamunda what is up", &m), "What is up");
        assert_eq!(strip_wake_word("  What is up ", &m), "What is up");
    }

    #[test]
    fn stop_words_only_stop() {
        for text in ["Stop.", "wait", "Hold on", "wait wait", "okay stop", "stop talking", "Shh"] {
            assert!(is_stop_command(text), "{text}");
        }
        for text in ["", "stop the server", "wait until the build finishes", "don't stop", "hello"]
        {
            assert!(!is_stop_command(text), "{text}");
        }
    }

    #[test]
    fn the_echo_of_bhippis_words_is_dropped() {
        let spoken = "I created the project and started the build.";
        assert_eq!(remove_echo("started the build. No, use Rust", spoken), "No, use Rust");
        assert_eq!(remove_echo("the project and started", spoken), "");
        // One matching word is not enough to call it echo.
        assert_eq!(remove_echo("the other one", spoken), "the other one");
        assert_eq!(remove_echo("make it blue", spoken), "make it blue");
    }

    // ── Endpointing ──

    fn run(e: &mut Endpointer, speech: bool, ms: u32) -> Option<Endpoint> {
        let mut last = None;
        for _ in 0..ms / FRAME_MS {
            last = e.frame(speech);
            if last.is_some() {
                return last;
            }
        }
        last
    }

    #[test]
    fn a_pause_ends_the_turn_after_the_gap_never_during_speech() {
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        assert_eq!(run(&mut e, false, 500), None);
        assert_eq!(run(&mut e, true, 3_000), None, "speech never ends a turn");
        e.set_text("Open the browser.");
        // A thinking pause shorter than the gap keeps the turn.
        assert_eq!(run(&mut e, false, DEFAULT_GAP_MS - 400), None);
        assert_eq!(run(&mut e, true, 400), None);
        assert_eq!(run(&mut e, false, DEFAULT_GAP_MS - 20), None);
        assert_eq!(e.frame(false), Some(Endpoint::EndOfTurn));
        assert_eq!(e.silence_ms(), DEFAULT_GAP_MS);
    }

    #[test]
    fn unfinished_words_get_a_longer_gap() {
        for (text, punctuated, unfinished) in [
            ("Open the browser and", true, true),
            ("So I was thinking, um", true, true),
            ("I want it like", false, true),
            ("Make the header blue,", false, true),
            ("Let me think...", true, true),
            ("Open the browser", true, true),
            ("Open the browser", false, false),
            ("Open the browser.", true, false),
            ("Is it done?", true, false),
            ("", true, false),
        ] {
            assert_eq!(looks_unfinished(text, punctuated), unfinished, "{text:?} {punctuated}");
        }
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        run(&mut e, true, 1_000);
        e.set_text("I want a page with a header and");
        assert_eq!(e.gap_ms(), DEFAULT_UNFINISHED_GAP_MS);
        assert_eq!(run(&mut e, false, 1_200), None, "0.8 s is not enough here");
        assert_eq!(run(&mut e, false, 500), Some(Endpoint::EndOfTurn));
        // The settings move both gaps.
        let c = EndpointConfig::new(1_200, 20);
        assert_eq!((c.gap_ms, c.unfinished_gap_ms, c.idle_cap_ms), (1_200, 2_100, 20_000));
    }

    #[test]
    fn nobody_speaking_stops_listening_at_the_cap() {
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        assert_eq!(run(&mut e, false, 11_980), None);
        assert_eq!(e.frame(false), Some(Endpoint::Idle));
        // Noise without words does not count as speaking: the cap still
        // runs from the start.
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        run(&mut e, false, 5_000);
        run(&mut e, true, 300);
        e.discard_noise();
        assert!(!e.heard());
        assert_eq!(run(&mut e, false, 6_700), Some(Endpoint::Idle));
        assert_eq!(e.elapsed_ms(), 12_000);
    }

    #[test]
    fn a_very_long_turn_is_cut() {
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        assert_eq!(run(&mut e, true, 89_980), None);
        assert_eq!(e.frame(true), Some(Endpoint::TooLong));
        assert_eq!(e.speech_ms(), MAX_TURN_MS);
    }

    #[test]
    fn live_words_count_as_speech() {
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        run(&mut e, false, 1_000);
        e.words_arrived();
        e.set_text("Hello.");
        assert!(e.heard());
        assert_eq!(run(&mut e, false, 1_600), Some(Endpoint::EndOfTurn));
    }

    // ── Echo and barge-in ──

    #[test]
    fn headphones_are_safe_from_echo() {
        for name in [
            "Headphones (Realtek(R) Audio)",
            "Headset Earphone (Jabra)",
            "AirPods Pro Hands-Free",
            "Galaxy Buds2",
        ] {
            assert!(is_headphones(name), "{name}");
        }
        for name in ["Speakers (Realtek(R) Audio)", "LG HDR 4K (NVIDIA High Definition Audio)", ""]
        {
            assert!(!is_headphones(name), "{name}");
        }
    }

    /// Frames until the guard says "interrupt" (or `None` within `ms`).
    fn barge(
        g: &mut EchoGuard,
        mic_db: f32,
        play: Option<f32>,
        path: EchoPath,
        ms: u32,
    ) -> Option<u32> {
        (1..=ms / FRAME_MS).find(|_| g.frame(mic_db, -60., play, path, true)).map(|n| n * FRAME_MS)
    }

    #[test]
    fn loud_sounds_that_are_not_a_voice_never_interrupt() {
        // A door, typing or a cough: loud for a whole second, never voiced.
        let mut g = EchoGuard::default();
        assert!(!(0..50).any(|_| g.frame(-20., -60., None, EchoPath::Safe, false)));
        // Speech is not voiced in every frame (consonants): half is enough.
        let mut g = EchoGuard::default();
        let at = (0..50).position(|i| g.frame(-25., -60., None, EchoPath::Safe, i % 2 == 0));
        assert_eq!(at, Some(12), "250 ms with 120 ms of it voiced");
    }

    #[test]
    fn speaking_over_a_reply_interrupts_after_a_quarter_second() {
        // Headphones: ordinary speech level interrupts after 250 ms.
        let mut g = EchoGuard::default();
        assert_eq!(barge(&mut g, -30., Some(-12.), EchoPath::Safe, 1_000), Some(260));
        // Nothing playing (thinking): the same.
        let mut g = EchoGuard::default();
        assert_eq!(barge(&mut g, -30., None, EchoPath::Open, 1_000), Some(260));
        // A cough (100 ms) does not.
        let mut g = EchoGuard::default();
        assert_eq!(barge(&mut g, -30., None, EchoPath::Open, 100), None);
        assert_eq!(barge(&mut g, -70., None, EchoPath::Open, 500), None, "the run was reset");
    }

    #[test]
    fn the_replys_own_echo_never_interrupts() {
        let mut g = EchoGuard::default();
        // Speakers: the reply plays at −12 dBFS and comes back at −30 dB at
        // the mic (18 dB down) for three seconds.
        assert_eq!(barge(&mut g, -30., Some(-12.), EchoPath::Open, 3_000), None);
        // It learned the room's echo level.
        assert!(g.coupling_db() < -10., "{}", g.coupling_db());
        // The user speaking clearly over it (−14 dB at the mic) interrupts.
        assert!(barge(&mut g, -14., Some(-12.), EchoPath::Open, 600).is_some());
        // A loud echo (as loud as the reply) right at the start is not speech
        // either: the guard starts by assuming the worst.
        let mut g = EchoGuard::default();
        assert_eq!(barge(&mut g, -13., Some(-12.), EchoPath::Open, 1_000), None);
        // Speech has to be well above the noise floor while it plays.
        let mut g = EchoGuard::default();
        assert!(g.is_speech(-45., -60., Some(-60.), EchoPath::Open), "inaudible: the plain rule");
        assert!(g.is_speech(-45., -60., None, EchoPath::Open));
        assert!(!g.is_speech(-45., -60., Some(-20.), EchoPath::Open), "playing raises the bar");
    }

    #[test]
    fn the_envelope_holds_the_recent_peak() {
        let mut env = Envelope::new(100);
        assert_eq!(env.push(None), None);
        assert_eq!(env.push(Some(-10.)), Some(-10.));
        for _ in 0..4 {
            assert_eq!(env.push(Some(-40.)), Some(-10.));
        }
        assert_eq!(env.push(Some(-40.)), Some(-40.), "the peak left the window");
        for _ in 0..5 {
            env.push(None);
        }
        assert_eq!(env.push(None), None);
    }

    // ── Sentences ──

    #[test]
    fn sentences_come_out_as_soon_as_they_end() {
        let mut c = SentenceChunker::default();
        assert!(c.push("Sure").is_empty());
        assert!(c.push("Sure.").is_empty(), "the sentence needs what follows its stop");
        assert_eq!(c.push("Sure. I'll"), ["Sure."]);
        assert!(c.push("Sure. I'll open it").is_empty());
        assert!(c.push("Sure. I'll open it now").is_empty());
        assert_eq!(c.push("Sure. I'll open it now! Version 3.5 is"), ["I'll open it now!"]);
        assert_eq!(
            c.push("Sure. I'll open it now! Version 3.5 is out.\n"),
            ["Version 3.5 is out."]
        );
        assert!(c.push("Sure. I'll open it now! Version 3.5 is out.\nDone").is_empty());
        assert_eq!(c.finish("Sure. I'll open it now! Version 3.5 is out.\nDone"), ["Done"]);
    }

    #[test]
    fn markdown_and_code_are_spoken_as_words() {
        let reply = "## Plan\n\n- Create **Atlas** in [Projects](bhippi://p).\n1. Run `cargo build`, e.g. now.\n```rust\nfn main() {}\n```\n| a | b |\nAll set?";
        let mut c = SentenceChunker::default();
        // Fed character by character, the result is the same as at once.
        let mut streamed = Vec::new();
        for (i, _) in reply.char_indices() {
            streamed.extend(c.push(&reply[..i]));
        }
        streamed.extend(c.finish(reply));
        assert_eq!(
            streamed,
            [
                "Plan",
                "Create Atlas in Projects.",
                "Run cargo build, e.g. now.",
                CODE_LINE,
                "All set?",
            ]
        );
        let mut whole = SentenceChunker::default();
        assert_eq!(whole.finish(reply), streamed);
        assert!(asks_question("All set?"));
        assert!(asks_question("Want me to start it? "));
        assert!(!asks_question("Done."));
    }

    #[test]
    fn long_replies_end_with_a_pointer_to_the_chat() {
        let mut c = SentenceChunker::new(40);
        let out = c.finish("One short sentence here. Another short sentence here. A third one.");
        assert_eq!(out, ["One short sentence here.", REST_IN_CHAT]);
        assert!(
            c.push("One short sentence here. Another short sentence here. A third one. More.")
                .is_empty()
        );
        // A replaced text starts over.
        assert_eq!(c.finish("New."), ["New."]);
    }

    // ── Chiming in ──

    #[test]
    fn nudges_are_gentle_and_once_per_turn() {
        let mut n = Nudger::new(true);
        n.new_turn(true);
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        run(&mut e, false, 5_980);
        assert_eq!(n.check(&e), None);
        e.frame(false);
        assert_eq!(n.check(&e), Some(NUDGE_QUIET));
        run(&mut e, false, 1_000);
        assert_eq!(n.check(&e), None, "once per turn");

        // No question asked: silence brings no nudge.
        n.new_turn(false);
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        run(&mut e, false, 8_000);
        assert_eq!(n.check(&e), None);

        // A minute of talking: at the next short pause.
        n.new_turn(false);
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        run(&mut e, true, 61_000);
        assert_eq!(n.check(&e), None, "not while speaking");
        run(&mut e, false, 500);
        assert_eq!(n.check(&e), Some(NUDGE_LONG));

        // The setting off: never.
        let mut off = Nudger::new(false);
        off.new_turn(true);
        let mut e = Endpointer::new(EndpointConfig::default(), true);
        run(&mut e, false, 8_000);
        assert_eq!(off.check(&e), None);
    }
}
