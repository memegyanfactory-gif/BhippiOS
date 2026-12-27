//! From one text to the next in small pieces, so that whoever reads or
//! writes in it keeps their place.

use std::collections::HashSet;
use std::ops::Range;

use bhippi_video::patch::Patch;

#[derive(Debug, Default, PartialEq)]
pub(super) struct Steps {
    /// What to put where, counted in letters of the old text.
    pub changes: Vec<(Range<usize>, String)>,
    /// The lines of the new text that say something else, counted from 0.
    pub lines: Vec<usize>,
}

pub(super) fn steps(old: &str, new: &str) -> Steps {
    if old == new {
        return Steps::default();
    }
    let was: Vec<&str> = old.split_inclusive('\n').collect();
    let now: Vec<&str> = new.split_inclusive('\n').collect();
    let mut begins = Vec::with_capacity(was.len() + 1);
    let mut at = 0;
    for line in &was {
        begins.push(at);
        at += line.chars().count();
    }
    begins.push(at);

    let mut out = Steps::default();
    for [a, b] in Patch::between(old, new).parts() {
        // What stands behind the last line break is not counted as a line here.
        let (a, b) = (within(a, was.len()), within(b, now.len()));
        if a.len() == b.len() {
            for (i, j) in a.zip(b) {
                if let Some((part, text)) = middle(was[i], now[j]) {
                    out.changes.push((begins[i] + part.start..begins[i] + part.end, text));
                }
                if bare(was[i]) != bare(now[j]) {
                    out.lines.push(j);
                }
            }
        } else {
            out.changes.push((begins[a.start]..begins[a.end], now[b.clone()].concat()));
            let known: HashSet<&str> = was[a].iter().map(|l| bare(l)).collect();
            out.lines.extend(b.filter(|j| !known.contains(bare(now[*j]))));
        }
    }
    if put(old, &out.changes) != new {
        // The end of the text was written in another way: then all between
        // the first and the last letter that differ.
        out.changes = middle(old, new).into_iter().collect();
    }
    out
}

fn within(r: Range<usize>, most: usize) -> Range<usize> {
    r.start.min(most)..r.end.min(most)
}

/// A line without what depends on the lines around it.
fn bare(line: &str) -> &str {
    line.trim_end().trim_end_matches(',')
}

/// The part in which two texts differ, in letters, and what stands there.
fn middle(old: &str, new: &str) -> Option<(Range<usize>, String)> {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let most = a.len().min(b.len());
    let head = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
    if head == a.len() && head == b.len() {
        return None;
    }
    let tail = a.iter().rev().zip(b.iter().rev()).take(most - head).take_while(|(a, b)| a == b);
    let tail = tail.count();
    Some((head..a.len() - tail, b[head..b.len() - tail].iter().collect()))
}

fn put(old: &str, changes: &[(Range<usize>, String)]) -> String {
    let (mut out, mut letters, mut at) = (String::with_capacity(old.len()), old.chars(), 0);
    for (part, text) in changes {
        out.extend(letters.by_ref().take(part.start - at));
        letters.by_ref().take(part.len()).for_each(drop);
        out.push_str(text);
        at = part.end;
    }
    out.extend(letters);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_different_moves() {
        let old = "{\n  { \"id\": \"a\", \"at\": 0 },\n  { \"id\": \"b\", \"at\": 9 }\n}\n";
        let new = old.replace("\"at\": 9", "\"at\": 12");
        let (s, at) = (steps(old, &new), old.find('9').unwrap());
        assert_eq!(s, Steps { changes: vec![(at..at + 1, "12".into())], lines: vec![2] });
        // Another line at the end gives the one before it a comma, no more.
        let new = old.replace("9 }\n", "9 },\n  { \"id\": \"c\", \"at\": 20 }\n");
        let s = steps(old, &new);
        assert_eq!((put(old, &s.changes), s.lines), (new, vec![3]));
        assert_eq!(steps(old, old), Steps::default());
    }

    #[test]
    fn any_text_becomes_any_other() {
        let mut dice = 7u64;
        let mut roll = |n: u64| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            (dice >> 33) % n
        };
        let words = ["lake", "ä", "\u{1F600}", "", "at: 12,", "  x", "end"];
        let mut text = |n: u64| {
            let mut out = String::new();
            for _ in 0..roll(n) {
                out.push_str(words[roll(words.len() as u64) as usize]);
                if roll(3) > 0 {
                    out.push('\n');
                }
            }
            out
        };
        for _ in 0..3_000 {
            let (a, b) = (text(14), text(14));
            let s = steps(&a, &b);
            assert_eq!(put(&a, &s.changes), b, "{a:?}");
            assert!(s.changes.windows(2).all(|w| w[0].0.end <= w[1].0.start), "{s:?}");
        }
    }
}
