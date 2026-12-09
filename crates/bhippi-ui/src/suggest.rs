//! Typing suggestions for the chat composer: learns how the user writes
//! prompts and offers the rest of the line as faded text after the caret,
//! taken with Tab, Right or a click.
//!
//! Two sources, the user's own words weighted far above the built-in ones:
//! - whole prompts sent before ("make sure it builds and …" finishes the
//!   way the user finished it last time), newest and most repeated first;
//! - word chains (which word the user puts after one or two others), for
//!   drafts no earlier prompt starts with.
//!
//! Learned from every message sent in a composer, and seeded at startup
//! with the user messages already in the database. Nothing leaves the machine.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Earlier prompts kept for whole-prompt matches.
const MAX_PROMPTS: usize = 600;
/// Longest suggestion shown, in characters (cut at a word end).
const MAX_SUGGESTION: usize = 90;
/// Most words a word chain adds.
const MAX_CHAIN: usize = 5;
/// Weight of what the user wrote against the built-in phrases.
const USER_WEIGHT: u32 = 4;
const STARTER_WEIGHT: u32 = 1;
/// Characters typed before anything is suggested.
const MIN_TYPED: usize = 2;

/// Common ways to start a prompt, so a fresh install suggests something.
const STARTERS: &[&str] = &[
    "fix the build errors",
    "fix the failing tests",
    "run the tests and fix any failures",
    "explain how this works",
    "explain what this code does",
    "write tests for this",
    "add tests for the new code",
    "can you check why it is not working",
    "can you make it faster",
    "make sure it works and builds without errors",
    "make it look better",
    "refactor this to be simpler",
    "review the changes and fix any bugs",
    "commit the changes",
    "commit and push the changes",
    "open a pull request",
    "update the readme",
    "add a button that",
    "add error handling",
    "remove the unused code",
    "what does this error mean",
    "why is this not working",
    "how do I run this project",
    "find where this is used",
    "continue where you left off",
];

#[derive(Debug, Clone)]
struct Prompt {
    text: String,
    lower: String,
    weight: u32,
    /// Higher is newer.
    stamp: u64,
}

#[derive(Debug, Default)]
pub struct PromptMemory {
    prompts: Vec<Prompt>,
    /// Word counts, for finishing the word being typed.
    words: HashMap<String, u32>,
    /// Word after one word.
    next1: HashMap<String, HashMap<String, u32>>,
    /// Word after two words.
    next2: HashMap<(String, String), HashMap<String, u32>>,
    clock: u64,
}

fn memory() -> &'static Mutex<PromptMemory> {
    static MEMORY: OnceLock<Mutex<PromptMemory>> = OnceLock::new();
    MEMORY.get_or_init(|| Mutex::new(PromptMemory::with_starters()))
}

/// Learns from a prompt the user sent.
pub fn learn(text: &str) {
    if let Ok(mut memory) = memory().lock() {
        memory.learn(text, USER_WEIGHT);
    }
}

/// Learns from prompts sent before this run, oldest first.
pub fn seed<I: IntoIterator<Item = String>>(texts: I) {
    if let Ok(mut memory) = memory().lock() {
        for text in texts {
            memory.learn(&text, USER_WEIGHT);
        }
    }
}

/// What to show after `text` (caret at its end), if anything.
pub fn complete(text: &str) -> Option<String> {
    memory().lock().ok()?.complete(text)
}

/// Splits into lowercase words (letters, digits, `'`, `-`, `_`).
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '-' | '_')))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\'' | '-' | '_')
}

/// The best-weighted key of a count table, with its share of the total.
fn best(table: &HashMap<String, u32>) -> Option<(&str, u32, f32)> {
    let total: u32 = table.values().sum();
    let (word, count) = table.iter().max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))?;
    Some((word.as_str(), *count, *count as f32 / total.max(1) as f32))
}

/// Cuts `s` to at most `max` characters, ending on a whole word.
fn trim_suggestion(s: &str, max: usize) -> String {
    let first_line = s.split('\n').next().unwrap_or_default();
    if first_line.chars().count() <= max {
        return first_line.trim_end().to_string();
    }
    let cut: String = first_line.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(space) if space > 0 => cut[..space].trim_end().to_string(),
        _ => cut,
    }
}

impl PromptMemory {
    pub fn with_starters() -> Self {
        let mut memory = Self::default();
        for starter in STARTERS {
            memory.learn(starter, STARTER_WEIGHT);
        }
        memory
    }

    pub fn learn(&mut self, text: &str, weight: u32) {
        let text = text.trim();
        // Bhippi's and the agents' own commands are not how the user writes.
        if text.is_empty() || text.starts_with('/') {
            return;
        }
        self.clock += 1;
        // Word chains from every line; long pastes count once, lightly.
        let chain_weight = if text.len() > 1500 { 1 } else { weight };
        for line in text.lines() {
            let ws = words(line);
            for (i, w) in ws.iter().enumerate() {
                *self.words.entry(w.clone()).or_default() += chain_weight;
                if i >= 1 {
                    *self
                        .next1
                        .entry(ws[i - 1].clone())
                        .or_default()
                        .entry(w.clone())
                        .or_default() += chain_weight;
                }
                if i >= 2 {
                    *self
                        .next2
                        .entry((ws[i - 2].clone(), ws[i - 1].clone()))
                        .or_default()
                        .entry(w.clone())
                        .or_default() += chain_weight;
                }
            }
        }
        // Whole prompts: short ones only (a pasted log is no prompt to repeat).
        if text.len() > 400 {
            return;
        }
        let lower = text.to_lowercase();
        if let Some(prompt) = self.prompts.iter_mut().find(|p| p.lower == lower) {
            prompt.weight += weight;
            prompt.stamp = self.clock;
            prompt.text = text.to_string();
            return;
        }
        self.prompts.push(Prompt { text: text.to_string(), lower, weight, stamp: self.clock });
        if self.prompts.len() > MAX_PROMPTS {
            // Forget the least used, oldest first.
            if let Some(ix) = self
                .prompts
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| (p.weight, p.stamp))
                .map(|(ix, _)| ix)
            {
                self.prompts.remove(ix);
            }
        }
    }

    pub fn complete(&self, text: &str) -> Option<String> {
        // Only on the line being typed, and only once something is typed.
        if text.ends_with('\n') || text.trim().chars().count() < MIN_TYPED {
            return None;
        }
        let suggestion = self.from_prompts(text).or_else(|| self.from_words(text))?;
        let suggestion = trim_suggestion(&suggestion, MAX_SUGGESTION);
        (!suggestion.trim().is_empty()).then_some(suggestion)
    }

    /// The rest of the best earlier prompt that starts like `text`.
    fn from_prompts(&self, text: &str) -> Option<String> {
        let typed = text.to_lowercase();
        // Leading spaces should not stop a match.
        let typed = typed.trim_start();
        let newest = self.clock.max(1) as f32;
        self.prompts
            .iter()
            .filter(|p| p.lower.len() > typed.len() && p.lower.starts_with(typed))
            .map(|p| (p, p.weight as f32 * (0.5 + p.stamp as f32 / newest)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            // The prompt's own casing for what follows.
            .and_then(|(p, _)| p.text.get(typed.len()..).map(str::to_string))
    }

    /// The rest of the word being typed and the words that usually follow.
    fn from_words(&self, text: &str) -> Option<String> {
        let ends_in_word = text.chars().last().is_some_and(is_word_char);
        let mut ws = words(text);
        let mut out = String::new();

        if ends_in_word {
            let partial = ws.pop()?;
            let prev = ws.last();
            // Words that follow the previous one count most, then any word.
            let follow = prev.and_then(|p| self.next1.get(p));
            let candidate = follow
                .and_then(|t| {
                    t.iter()
                        .filter(|(w, _)| w.len() > partial.len() && w.starts_with(&partial))
                        .max_by_key(|(w, c)| (**c, std::cmp::Reverse(w.len())))
                        .map(|(w, _)| w.clone())
                })
                .or_else(|| {
                    self.words
                        .iter()
                        .filter(|(w, c)| {
                            w.len() > partial.len() && w.starts_with(&partial) && **c >= 2
                        })
                        .max_by_key(|(w, c)| (**c, std::cmp::Reverse(w.len())))
                        .map(|(w, _)| w.clone())
                });
            match candidate {
                Some(word) => {
                    out.push_str(&word[partial.len()..]);
                    ws.push(word);
                }
                // A finished word: carry on with what follows it.
                None if self.words.contains_key(&partial) => ws.push(partial),
                None => return None,
            }
            // After finishing a word, only chain on when confident.
            for _ in 0..MAX_CHAIN {
                match self.next_word(&ws, 0.5, 2) {
                    Some(next) => {
                        out.push(' ');
                        out.push_str(&next);
                        ws.push(next);
                    }
                    None => break,
                }
            }
        } else if text.ends_with(' ') {
            for i in 0..MAX_CHAIN {
                // The first word may be less sure than the ones after it.
                let (share, min) = if i == 0 { (0.34, 2) } else { (0.5, 2) };
                match self.next_word(&ws, share, min) {
                    Some(next) => {
                        if !out.is_empty() {
                            out.push(' ');
                        }
                        out.push_str(&next);
                        ws.push(next);
                    }
                    None => break,
                }
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// The likely next word after `ws`, if it is likely enough.
    fn next_word(&self, ws: &[String], min_share: f32, min_count: u32) -> Option<String> {
        let n = ws.len();
        if n >= 2
            && let Some(table) = self.next2.get(&(ws[n - 2].clone(), ws[n - 1].clone()))
            && let Some((word, count, share)) = best(table)
            && count >= min_count
            && share >= min_share
        {
            return Some(word.to_string());
        }
        let table = self.next1.get(ws.last()?)?;
        let (word, count, share) = best(table)?;
        // One word of context needs more evidence than two.
        (count >= min_count + 1 && share >= min_share + 0.1).then(|| word.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> PromptMemory {
        PromptMemory::default()
    }

    #[test]
    fn finishes_an_earlier_prompt_in_its_own_casing() {
        let mut m = fresh();
        m.learn("Make sure it builds on Windows", USER_WEIGHT);
        assert_eq!(m.complete("make su").as_deref(), Some("re it builds on Windows"));
    }

    #[test]
    fn newest_and_most_used_prompt_wins() {
        let mut m = fresh();
        m.learn("fix the login page", USER_WEIGHT);
        m.learn("fix the sidebar", USER_WEIGHT);
        m.learn("fix the sidebar", USER_WEIGHT);
        assert_eq!(m.complete("fix the ").as_deref(), Some("sidebar"));
    }

    #[test]
    fn user_prompts_beat_starters() {
        let mut m = PromptMemory::with_starters();
        m.learn("fix the build on the release branch", USER_WEIGHT);
        assert_eq!(m.complete("fix the b").as_deref(), Some("uild on the release branch"));
    }

    #[test]
    fn word_chains_cover_drafts_no_prompt_starts_with() {
        let mut m = fresh();
        for _ in 0..3 {
            m.learn("please run the smoke tests", USER_WEIGHT);
        }
        // No earlier prompt starts with this, but the words do follow.
        assert_eq!(m.complete("now run the sm").as_deref(), Some("oke tests"));
    }

    #[test]
    fn nothing_for_short_or_unknown_text_or_commands() {
        let mut m = fresh();
        m.learn("/clear", USER_WEIGHT);
        assert_eq!(m.complete("/c"), None);
        assert_eq!(m.complete("a"), None);
        assert_eq!(m.complete("zzqx"), None);
        assert_eq!(m.complete("hello\n"), None);
    }

    #[test]
    fn long_suggestions_end_on_a_word() {
        let s = trim_suggestion(&"word ".repeat(40), 22);
        assert!(s.chars().count() <= 22);
        assert!(s.ends_with("word"));
    }
}
