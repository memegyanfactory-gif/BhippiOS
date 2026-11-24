//! The wake word: "Chamunda" opens the Orchestrator, "Chamunda end" stops.
//!
//! Recognisers rarely spell an unusual name the same way twice ("Chamunda",
//! "Jamunda", "cha munda", "come under"), so words are compared by sound:
//! each candidate (one to three words joined) is reduced to a rough phonetic
//! key and compared with the wake word's key by edit distance. The
//! sensitivity slider moves the similarity needed.

/// The wake word.
pub const WAKE_WORD: &str = "Chamunda";

/// Words after the wake word that mean "stop". Recognisers often hear
/// "end" as "and".
const END_WORDS: [&str; 6] = ["end", "and", "ends", "ending", "ended", "stop"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeEvent {
    /// "Chamunda": open the Orchestrator and listen.
    Open,
    /// "Chamunda end": stop listening and close.
    End,
}

#[derive(Debug, Clone)]
pub struct WakeMatcher {
    key: String,
    /// Similarity (0–1) a candidate needs.
    threshold: f32,
}

impl Default for WakeMatcher {
    fn default() -> Self {
        Self::new(WAKE_WORD, 0.5)
    }
}

impl WakeMatcher {
    /// `sensitivity` 0–1: higher accepts looser matches (more false wakes,
    /// fewer misses).
    pub fn new(word: &str, sensitivity: f32) -> Self {
        Self { key: phonetic(word), threshold: threshold(sensitivity) }
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    /// Phrases a constrained recogniser should listen for.
    pub fn phrases() -> Vec<String> {
        vec![WAKE_WORD.to_string(), format!("{WAKE_WORD} end")]
    }

    /// The best match in `text`: its similarity and the word range it covers.
    pub fn best_match(&self, text: &str) -> Option<(f32, usize, usize)> {
        let words = words(text);
        let mut best: Option<(f32, usize, usize)> = None;
        for start in 0..words.len() {
            for len in 1..=3.min(words.len() - start) {
                let joined: String = words[start..start + len].concat();
                let score = sound_similarity(&phonetic(&joined), &self.key);
                if best.is_none_or(|(b, _, _)| score > b) {
                    best = Some((score, start, len));
                }
            }
        }
        best
    }

    /// What `text` (one recognised segment) asks for, if anything.
    pub fn detect(&self, text: &str) -> Option<WakeEvent> {
        let (score, start, len) = self.best_match(text)?;
        if score < self.threshold {
            return None;
        }
        let words = words(text);
        let after = &words[start + len..];
        if after.iter().take(2).any(|w| END_WORDS.contains(&w.as_str())) {
            Some(WakeEvent::End)
        } else {
            Some(WakeEvent::Open)
        }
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
    fn phonetic_keys() {
        assert_eq!(phonetic("Chamunda"), "Xamanda");
        assert_eq!(phonetic("Jamoonda"), "Xamanda");
        assert_eq!(phonetic("cash"), "kaX");
        assert_eq!(similarity("abc", "abc"), 1.);
        assert_eq!(similarity("", ""), 1.);
        assert!((similarity("kitten", "sitting") - (1. - 3. / 7.)).abs() < 1e-6);
    }
}
