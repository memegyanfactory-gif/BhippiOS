//! The wake word and the stop phrase: "Chamunda" (or the user's own wake
//! word) opens the Orchestrator and starts a conversation; "Chamunda stop"
//! (or their own stop phrase; "Chamunda end" too) ends it.
//!
//! Recognisers rarely spell an unusual name the same way twice ("Chamunda",
//! "Jamunda", "cha munda", "come under"), so words are compared by sound:
//! each candidate (a few words joined) is reduced to a rough phonetic key
//! and compared with the phrase's key by edit distance. The sensitivity
//! slider moves the similarity needed.

/// The wake word unless the user picked another (Settings › Voice).
pub const WAKE_WORD: &str = "Chamunda";
/// The stop phrase unless the user picked another.
pub const STOP_PHRASE: &str = "Chamunda stop";
/// The most words a wake word or stop phrase may have.
pub const MAX_PHRASE_WORDS: usize = 4;

/// Words after the wake word that mean "stop". Recognisers often hear
/// "end" as "and".
const END_WORDS: [&str; 6] = ["end", "and", "ends", "ending", "ended", "stop"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeEvent {
    /// The wake word: open the Orchestrator and listen.
    Open,
    /// The stop phrase (or the wake word then "end"): stop listening and close.
    End,
}

#[derive(Debug, Clone)]
pub struct WakeMatcher {
    wake: String,
    key: String,
    /// Words in the wake word.
    wake_len: usize,
    stop: String,
    stop_key: String,
    stop_len: usize,
    /// The stop phrase's words after the wake word, when it starts with it
    /// ("stop" in "Chamunda stop").
    stop_tail: Option<String>,
    /// Similarity (0–1) a candidate needs.
    threshold: f32,
}

impl Default for WakeMatcher {
    fn default() -> Self {
        Self::new(WAKE_WORD, 0.5)
    }
}

/// The stop phrase that goes with a wake word: "<wake word> stop".
pub fn default_stop_for(wake: &str) -> String {
    if words(wake) == words(WAKE_WORD) { STOP_PHRASE.to_string() } else { format!("{wake} stop") }
}

/// A typed or heard phrase made tidy: words with their outer punctuation
/// removed, single spaces ("Hey, Bhippi!" → "Hey Bhippi").
pub fn tidy_phrase(text: &str) -> String {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Checks a wake word and stop phrase (Settings › Voice): one to four
/// words each, long enough to tell apart from other speech, and not the
/// same. Returns them tidied, or why not.
pub fn validate_phrases(wake: &str, stop: &str) -> Result<(String, String), String> {
    let (wake, stop) = (tidy_phrase(wake), tidy_phrase(stop));
    for (name, phrase) in [("The wake word", &wake), ("The stop phrase", &stop)] {
        let n = words(phrase).len();
        if n == 0 {
            return Err(format!("{name} cannot be empty."));
        }
        if n > MAX_PHRASE_WORDS {
            return Err(format!("{name} can have at most {MAX_PHRASE_WORDS} words."));
        }
        if phonetic(phrase).chars().count() < 3 {
            return Err(format!("{name} is too short to tell apart from other speech."));
        }
    }
    if words(&wake) == words(&stop) {
        return Err("The wake word and the stop phrase must be different.".into());
    }
    Ok((wake, stop))
}

impl WakeMatcher {
    /// `word` as the wake word with its default stop phrase. `sensitivity`
    /// 0–1: higher accepts looser matches (more false wakes, fewer misses).
    pub fn new(word: &str, sensitivity: f32) -> Self {
        Self::with_stop(word, &default_stop_for(word), sensitivity)
    }

    /// A wake word and a stop phrase of the user's own.
    pub fn with_stop(wake: &str, stop: &str, sensitivity: f32) -> Self {
        let (wake_words, stop_words) = (words(wake), words(stop));
        let stop_tail = (stop_words.len() > wake_words.len()
            && stop_words[..wake_words.len()] == wake_words[..])
            .then(|| stop_words[wake_words.len()..].concat());
        Self {
            wake: wake.trim().to_string(),
            key: phonetic(&wake_words.concat()),
            wake_len: wake_words.len().max(1),
            stop: stop.trim().to_string(),
            stop_key: phonetic(&stop_words.concat()),
            stop_len: stop_words.len().max(1),
            stop_tail,
            threshold: threshold(sensitivity),
        }
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    pub fn wake_word(&self) -> &str {
        &self.wake
    }

    pub fn stop_phrase(&self) -> &str {
        &self.stop
    }

    /// Phrases a constrained recogniser should listen for.
    pub fn phrases(&self) -> Vec<String> {
        let mut phrases = vec![self.wake.clone(), self.stop.clone()];
        let end = format!("{} end", self.wake);
        if !phrases.contains(&end) {
            phrases.push(end);
        }
        phrases
    }

    /// The best match of `key` in `words`, over runs of `lens` words.
    fn best_of(
        words: &[String],
        key: &str,
        lens: std::ops::RangeInclusive<usize>,
    ) -> Option<(f32, usize, usize)> {
        let mut best: Option<(f32, usize, usize)> = None;
        for start in 0..words.len() {
            for len in lens.clone() {
                if len == 0 || start + len > words.len() {
                    continue;
                }
                let joined: String = words[start..start + len].concat();
                let score = sound_similarity(&phonetic(&joined), key);
                if best.is_none_or(|(b, _, _)| score > b) {
                    best = Some((score, start, len));
                }
            }
        }
        best
    }

    /// The best match of the wake word in `text`: its similarity and the
    /// word range it covers.
    pub fn best_match(&self, text: &str) -> Option<(f32, usize, usize)> {
        let most = (self.wake_len + 2).max(3);
        Self::best_of(&words(text), &self.key, 1..=most)
    }

    /// Whether `text` holds the stop phrase on its own terms (a stop phrase
    /// that does not start with the wake word, matched as a whole).
    fn says_stop_phrase(&self, words: &[String]) -> bool {
        if self.stop_tail.is_some() {
            return false;
        }
        let lens = self.stop_len.saturating_sub(1).max(1)..=self.stop_len + 1;
        Self::best_of(words, &self.stop_key, lens).is_some_and(|(s, _, _)| s >= self.threshold)
    }

    /// Whether the words after the wake word mean "stop": "end" (and its
    /// mishearings), "stop", or the rest of the stop phrase.
    fn stops_after_wake(&self, after: &[String]) -> bool {
        if after.iter().take(2).any(|w| END_WORDS.contains(&w.as_str())) {
            return true;
        }
        let Some(tail) = &self.stop_tail else { return false };
        let tail_key = phonetic(tail);
        let most = after.len().min(MAX_PHRASE_WORDS);
        (1..=most).any(|n| sound_similarity(&phonetic(&after[..n].concat()), &tail_key) >= 0.75)
    }

    /// What `text` (one recognised segment) asks for, if anything.
    pub fn detect(&self, text: &str) -> Option<WakeEvent> {
        let words = words(text);
        if self.says_stop_phrase(&words) {
            return Some(WakeEvent::End);
        }
        let (score, start, len) = self.best_match(text)?;
        if score < self.threshold {
            return None;
        }
        if self.stops_after_wake(&words[start + len..]) {
            Some(WakeEvent::End)
        } else {
            Some(WakeEvent::Open)
        }
    }

    /// Whether `text` asks to stop (the stop phrase, or the wake word then
    /// "end"), wherever it was said in a turn.
    pub fn is_stop(&self, text: &str) -> bool {
        self.detect(text) == Some(WakeEvent::End)
    }
}

/// Sensitivity 0 needs an exact phonetic match; 1 accepts 65% similar.
pub fn threshold(sensitivity: f32) -> f32 {
    0.95 - 0.3 * sensitivity.clamp(0., 1.)
}

/// Lower-case ASCII words, punctuation dropped.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == '-')
        .map(|w| w.chars().filter(char::is_ascii_alphanumeric).collect::<String>())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_lowercase())
        .collect()
}

/// A rough sound key: similar-sounding spellings get the same key.
/// "ch", "sh", "j" → one sound; c/k/q → k; z → s; all vowels alike; h
/// dropped; doubled sounds collapsed.
pub fn phonetic(word: &str) -> String {
    let mut s: String =
        word.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()).collect();
    for (from, to) in [
        ("tch", "X"),
        ("ch", "X"),
        ("sh", "X"),
        ("j", "X"),
        ("ph", "f"),
        ("ck", "k"),
        ("q", "k"),
        ("x", "ks"),
        ("z", "s"),
        ("c", "k"),
        ("v", "f"),
        ("h", ""),
    ] {
        s = s.replace(from, to);
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let c = if "aeiouy".contains(c) { 'a' } else { c };
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// [`similarity`] with a different first sound counting double: the
/// opening consonant is what tells "Chamunda" from "commander" or "the mondo".
pub fn sound_similarity(a: &str, b: &str) -> f32 {
    let longest = a.chars().count().max(b.chars().count());
    let first_differs =
        matches!((a.chars().next(), b.chars().next()), (Some(x), Some(y)) if x != y);
    if longest == 0 || !first_differs {
        return similarity(a, b);
    }
    (similarity(a, b) - 1. / longest as f32).max(0.)
}

/// 1 − edit distance / longer length.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut row = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            row[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(row[j] + 1);
        }
        prev = row;
    }
    1. - prev[b.len()] as f32 / longest as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(text: &str) -> Option<WakeEvent> {
        WakeMatcher::default().detect(text)
    }

    #[test]
    fn the_wake_word_opens() {
        for text in ["Chamunda", "chamunda.", "Hey, Chamunda!", "CHAMUNDA"] {
            assert_eq!(detect(text), Some(WakeEvent::Open), "{text}");
        }
    }

    #[test]
    fn common_mishearings_still_open() {
        for text in ["Jamunda", "Shamunda", "Chamonda", "cha munda", "Chamundah", "Chamoonda"] {
            assert_eq!(detect(text), Some(WakeEvent::Open), "{text}");
        }
    }

    #[test]
    fn the_wake_word_then_end_stops() {
        for text in ["Chamunda end", "chamunda, end.", "Jamunda and", "Chamunda stop"] {
            assert_eq!(detect(text), Some(WakeEvent::End), "{text}");
        }
    }

    #[test]
    fn ordinary_speech_does_not_wake() {
        for text in [
            "",
            "hello there",
            "open the browser",
            "commander",
            "the mondo",
            "come under",
            "come Honda",
            "the end",
            "make a new project called invoice tracker",
            "and",
        ] {
            assert_eq!(detect(text), None, "{text}");
        }
    }

    #[test]
    fn sensitivity_moves_the_line() {
        // "come Honda" sounds 71% like "Chamunda".
        let strict = WakeMatcher::new(WAKE_WORD, 0.);
        let loose = WakeMatcher::new(WAKE_WORD, 1.);
        assert_eq!(strict.detect("come Honda"), None);
        assert_eq!(loose.detect("come Honda"), Some(WakeEvent::Open));
        assert_eq!(loose.detect("commander"), None);
        assert_eq!(strict.detect("Chamunda"), Some(WakeEvent::Open));
        // Sensitivity 0 still allows spelling variants with the same sound.
        assert_eq!(strict.detect("Jamonda"), Some(WakeEvent::Open));
        assert!(threshold(0.) > threshold(0.5) && threshold(0.5) > threshold(1.));
    }

    #[test]
    fn chamunda_stop_and_end_both_stop() {
        let m = WakeMatcher::default();
        assert_eq!(m.stop_phrase(), STOP_PHRASE);
        for text in [
            "Chamunda stop",
            "chamunda, stop!",
            "Jamunda stop.",
            "okay Chamunda stop now",
            "Chamunda end",
        ] {
            assert!(m.is_stop(text), "{text}");
        }
        for text in ["Chamunda", "stop", "please stop the build", "Chamunda open the browser"] {
            assert!(!m.is_stop(text), "{text}");
        }
    }

    #[test]
    fn a_custom_wake_word_and_stop_phrase_are_matched_by_sound() {
        let m = WakeMatcher::with_stop("Hey Bhippi", "Goodbye Bhippi", 0.5);
        for text in ["hey bhippi", "Hey, Bhippi!", "HEY BIPPY", "hey bhippy open it"] {
            assert_eq!(m.detect(text), Some(WakeEvent::Open), "{text}");
        }
        for text in ["goodbye bhippi", "Good bye, Bippy.", "okay goodbye bhippi", "hey bhippi end"]
        {
            assert_eq!(m.detect(text), Some(WakeEvent::End), "{text}");
        }
        for text in ["", "hello there", "goodbye", "happy birthday", "the hippie movement"] {
            assert_eq!(m.detect(text), None, "{text}");
        }
        // The old words do nothing now.
        assert_eq!(m.detect("Chamunda"), None);
        assert_eq!(m.phrases(), vec!["Hey Bhippi", "Goodbye Bhippi", "Hey Bhippi end"]);
    }

    #[test]
    fn a_stop_phrase_built_on_the_wake_word_needs_its_tail() {
        let m = WakeMatcher::with_stop("Jarvis", "Jarvis that's all", 0.5);
        assert_eq!(m.detect("Jarvis"), Some(WakeEvent::Open));
        assert_eq!(m.detect("jarvis, that's all."), Some(WakeEvent::End));
        assert_eq!(m.detect("Jarvis thats al"), Some(WakeEvent::End));
        assert_eq!(m.detect("Jarvis open the notes"), Some(WakeEvent::Open));
        // A wake word of its own gets "<wake word> stop" by default.
        let own = WakeMatcher::new("Jarvis", 0.5);
        assert_eq!(own.stop_phrase(), "Jarvis stop");
        assert!(own.is_stop("Jarvis, stop"));
    }

    #[test]
    fn phrases_are_checked_before_saving() {
        assert_eq!(
            validate_phrases("  Hey, Bhippi! ", "goodbye   bhippi."),
            Ok(("Hey Bhippi".into(), "goodbye bhippi".into()))
        );
        assert!(validate_phrases("", "stop it").is_err());
        assert!(validate_phrases("one two three four five", "stop it").is_err());
        assert!(validate_phrases("Chamunda", "chamunda!").is_err(), "the same words");
        assert!(validate_phrases("Hi", "stop it").is_err(), "too short");
        assert!(validate_phrases("Chamunda", "Chamunda stop").is_ok());
        assert_eq!(default_stop_for("chamunda"), STOP_PHRASE);
        assert_eq!(default_stop_for("Jarvis"), "Jarvis stop");
    }

    #[test]
    fn phonetic_keys() {
        assert_eq!(phonetic("Chamunda"), "Xamanda");
        assert_eq!(phonetic("Jamoonda"), "Xamanda");
        assert_eq!(phonetic("cash"), "kaX");
        assert_eq!(similarity("abc", "abc"), 1.);
        assert_eq!(similarity("", ""), 1.);
        assert!((similarity("kitten", "sitting") - (1. - 3. / 7.)).abs() < 1e-6);
    }
}
