//! What changed between two texts, line by line, small enough to keep one
//! for every step. Of a line that only moved in time just the new time is
//! kept, so shifting two thousand clips stays small too.

use std::collections::HashMap;
use std::ops::Range;

use crate::json::{Json, Node, quote};

/// One place where lines were exchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hunk {
    /// So many lines stay as they are before it.
    skip: usize,
    /// So many old lines go.
    out: usize,
    /// These come instead.
    lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    New(String),
    /// Made from an old line of the same place: so much of its start and of
    /// its end, with this between them.
    Like {
        old: usize,
        head: usize,
        tail: usize,
        middle: String,
    },
}

/// The way from one text to another.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Patch(Vec<Hunk>);

/// What a line is about: its ID when it has one.
fn key(line: &str) -> &str {
    let Some(i) = line.find("\"id\": \"").map(|i| i + 7) else { return line.trim() };
    line[i..].find('"').map_or(line, |n| &line[i..i + n])
}

/// The longest run of pairs that go up on both sides; `pairs` goes up on the left.
fn rising(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; pairs.len()];
    for (i, (_, b)) in pairs.iter().enumerate() {
        let n = ends.partition_point(|e| pairs[*e].1 < *b);
        before[i] = n.checked_sub(1).map(|n| ends[n]);
        if n == ends.len() { ends.push(i) } else { ends[n] = i }
    }
    let mut out = Vec::with_capacity(ends.len());
    let mut at = ends.last().copied();
    while let Some(i) = at {
        out.push(pairs[i]);
        at = before[i];
    }
    out.reverse();
    out
}

/// The lines that are the same in both, in order, without crossing.
fn same(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let mut seen: HashMap<&str, (usize, usize, usize, usize)> = HashMap::with_capacity(a.len());
    for (i, l) in a.iter().enumerate() {
        let e = seen.entry(l).or_default();
        *e = (e.0 + 1, i, e.2, e.3);
    }
    for (i, l) in b.iter().enumerate() {
        if let Some(e) = seen.get_mut(l) {
            (e.2, e.3) = (e.2 + 1, i);
        }
    }
    let mut pairs: Vec<(usize, usize)> =
        seen.values().filter(|e| e.0 == 1 && e.2 == 1).map(|e| (e.1, e.3)).collect();
    pairs.sort_unstable();
    rising(&pairs)
}

fn like(old: &str, i: usize, new: &str) -> Line {
    let mut head = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(head) || !new.is_char_boundary(head) {
        head -= 1;
    }
    let (o, n) = (&old[head..], &new[head..]);
    let mut tail = o.bytes().rev().zip(n.bytes().rev()).take_while(|(a, b)| a == b).count();
    while !o.is_char_boundary(o.len() - tail) || !n.is_char_boundary(n.len() - tail) {
        tail -= 1;
    }
    if head + tail < 12 {
        return Line::New(new.to_string());
    }
    Line::Like { old: i, head, tail, middle: n[..n.len() - tail].to_string() }
}

/// A text in its lines, and back.
pub(crate) fn lines(text: &str) -> Vec<Box<str>> {
    text.split('\n').map(Into::into).collect()
}
pub(crate) fn text(lines: &[Box<str>]) -> String {
    lines.join("\n")
}

impl Patch {
    pub fn between(old: &str, new: &str) -> Self {
        let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
        let start = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
        let (x, y) = (&a[start..], &b[start..]);
        let end = x.iter().rev().zip(y.iter().rev()).take_while(|(a, b)| a == b).count();
        let (x, y) = (&x[..x.len() - end], &y[..y.len() - end]);
        let mut fixed = same(x, y);
        fixed.push((x.len(), y.len()));
        let mut hunks: Vec<Hunk> = Vec::new();
        let (mut i, mut j, mut skip) = (0, 0, start);
        for (to_i, to_j) in fixed {
            // What is alike right after the last line and right before this one.
            while i < to_i && j < to_j && x[i] == y[j] {
                (i, j, skip) = (i + 1, j + 1, skip + 1);
            }
            let (mut ei, mut ej) = (to_i, to_j);
            while ei > i && ej > j && x[ei - 1] == y[ej - 1] {
                (ei, ej) = (ei - 1, ej - 1);
            }
            if ei > i || ej > j {
                let olds = &x[i..ei];
                let by_key: HashMap<&str, usize> =
                    olds.iter().enumerate().map(|(n, l)| (key(l), n)).collect();
                let line = |(n, l): (usize, &&str)| {
                    let old = by_key.get(key(l)).copied();
                    let old = old.or((n < olds.len() && olds.len() == ej - j).then_some(n));
                    old.map_or_else(|| Line::New((*l).to_string()), |o| like(olds[o], o, l))
                };
                let lines = y[j..ej].iter().enumerate().map(line).collect();
                hunks.push(Hunk { skip, out: ei - i, lines });
                skip = 0;
            }
            skip += to_i - ei + 1;
            (i, j) = (to_i + 1, to_j + 1);
        }
        Self(hunks)
    }

    /// The new text, or none when this patch does not belong to `old`.
    pub fn apply(&self, old: &str) -> Option<String> {
        let mut lines = lines(old);
        self.change(&mut lines)?;
        Some(text(&lines))
    }

    /// The same on a text in lines. Lines that stay are only moved, so a long
    /// row of patches on a big text is quick.
    pub(crate) fn change(&self, lines: &mut Vec<Box<str>>) -> Option<()> {
        let mut out = Vec::with_capacity(lines.len() + 8);
        let mut old = std::mem::take(lines).into_iter();
        for h in &self.0 {
            if old.len() < h.skip.checked_add(h.out)? {
                return None;
            }
            out.extend(old.by_ref().take(h.skip));
            let olds: Vec<Box<str>> = old.by_ref().take(h.out).collect();
            for l in &h.lines {
                out.push(match l {
                    Line::New(t) => t.as_str().into(),
                    Line::Like { old, head, tail, middle } => {
                        let old = olds.get(*old)?;
                        let end = old.len().checked_sub(*tail).filter(|e| e >= head)?;
                        [old.get(..*head)?, middle, old.get(end..)?].concat().into()
                    }
                });
            }
        }
        out.extend(old);
        *lines = out;
        Some(())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Where it changes something: the lines that go, and those that stand
    /// there instead, each counted in its own text.
    pub fn parts(&self) -> impl Iterator<Item = [Range<usize>; 2]> + '_ {
        let (mut old, mut new) = (0, 0);
        self.0.iter().map(move |h| {
            let (a, b) = (old + h.skip, new + h.skip);
            (old, new) = (a + h.out, b + h.lines.len());
            [a..old, b..new]
        })
    }

    /// About how many bytes it takes.
    pub(crate) fn size(&self) -> usize {
        let line = |l: &Line| match l {
            Line::New(t) => t.len() + 3,
            Line::Like { middle, .. } => middle.len() + 14,
        };
        self.0.iter().map(|h| 8 + h.lines.iter().map(line).sum::<usize>()).sum()
    }

    /// As JSON in one line: `[[skip, out, "a new line", [old, head, tail, "middle"]], …]`.
    pub fn write(&self, out: &mut String) {
        use std::fmt::Write as _;
        out.push('[');
        for (n, h) in self.0.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{}", h.skip, h.out);
            for l in &h.lines {
                out.push(',');
                match l {
                    Line::New(t) => quote(out, t),
                    Line::Like { old, head, tail, middle } => {
                        let _ = write!(out, "[{old},{head},{tail},");
                        quote(out, middle);
                        out.push(']');
                    }
                }
            }
            out.push(']');
        }
        out.push(']');
    }

    pub fn read(n: &Node) -> Option<Self> {
        let whole = |n: &Node| match n.what {
            Json::Number(v) if v >= 0.0 && v.fract() == 0.0 => Some(v as usize),
            _ => None,
        };
        let text = |n: &Node| match &n.what {
            Json::Text(t) => Some(t.to_string()),
            _ => None,
        };
        let hunk = |n: &Node| -> Option<Hunk> {
            let Json::List(l) = &n.what else { return None };
            let line = |n: &Node| match &n.what {
                Json::List(l) if l.len() == 4 => Some(Line::Like {
                    old: whole(&l[0])?,
                    head: whole(&l[1])?,
                    tail: whole(&l[2])?,
                    middle: text(&l[3])?,
                }),
                _ => Some(Line::New(text(n)?)),
            };
            let lines = l.get(2..)?.iter().map(line).collect::<Option<_>>()?;
            Some(Hunk { skip: whole(&l[0])?, out: whole(&l[1])?, lines })
        };
        let Json::List(l) = &n.what else { return None };
        Some(Self(l.iter().map(hunk).collect::<Option<_>>()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn it_says_which_lines_are_others() {
        let old = "a\nb\nc\nd\ne\nf";
        let parts = |new: &str| Patch::between(old, new).parts().collect::<Vec<_>>();
        assert!(parts(old).is_empty());
        assert_eq!(parts("a\nB\nc\nd\ne\nf"), [[1..2, 1..2]]);
        assert_eq!(parts("a\nc\nd\nx\ny\ne\nf"), [[1..2, 1..1], [4..4, 3..5]]);
        assert_eq!(parts("z\na\nb\nc\nd\ne"), [[0..0, 0..1], [5..6, 6..6]]);
    }

    fn there(old: &str, new: &str) -> Patch {
        let p = Patch::between(old, new);
        assert_eq!(p.apply(old).as_deref(), Some(new), "{old:?} to {new:?} by {p:?}");
        let mut t = String::new();
        p.write(&mut t);
        let back = Patch::read(&json::read(&t).expect("valid JSON")).expect("a patch");
        assert_eq!(back, p, "{t}");
        p
    }

    #[test]
    fn from_one_text_to_the_other() {
        let all =
            ["", "\n", "a", "a\n", "a\nb\nc\n", "a\nc\n", "c\nb\na\n", "a\nb\nb\nb\nc", "x\ny"];
        for a in all {
            for b in all {
                assert_eq!(there(a, b).is_empty(), a == b);
            }
        }
        // Letters of several bytes are never cut in the middle.
        there("{\"id\": \"a\", \"text\": \"Grüße é\"}", "{\"id\": \"a\", \"text\": \"Grüße è\"}");
        assert_eq!(
            there("a\nb", "a\nb").apply("something\nelse\nthat is longer").as_deref(),
            Some("something\nelse\nthat is longer")
        );
        assert_eq!(there("a\nb\nc\nd", "a\nb\nc\ne").apply("a"), None);
    }

    #[test]
    fn a_shift_of_two_thousand_clips_stays_small() {
        let file = |by: usize, without: usize| -> String {
            let mut t = String::from("{\n  \"clips\": [\n");
            for i in (0..2000).filter(|i| *i != without) {
                t.push_str(&format!(
                    "    {{ \"id\": \"clip-{i}\", \"source\": \"lake\", \"at\": {}, \"length\": 3, \"scale\": 1.2, \"look\": \"kodak\" }},\n",
                    i * 3 + if i > without { by } else { 0 }
                ));
            }
            t.push_str("  ]\n}\n");
            t
        };
        let (a, b) = (file(0, 5000), file(17, 3));
        let p = there(&a, &b);
        let mut t = String::new();
        p.write(&mut t);
        assert!(t.len() < 60_000, "{} bytes for a text of {}", t.len(), a.len());
        let one = there(&a, &a.replacen("\"at\": 300,", "\"at\": 301,", 1));
        let mut t = String::new();
        one.write(&mut t);
        assert!(t.len() < 60, "{t}");
    }

    #[test]
    fn any_two_texts_by_chance() {
        let mut seed = 7u64;
        let mut die = |n: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        for _ in 0..3000 {
            let mut lines: Vec<String> = (0..die(14))
                .map(|_| match die(3) {
                    0 => "},".to_string(),
                    1 => format!("x{}", die(4)),
                    _ => format!("{{ \"id\": \"c{}\", \"at\": {} }}", die(6), die(50)),
                })
                .collect();
            let old = lines.join("\n");
            for _ in 0..die(6) {
                let i = die(lines.len() as u64 + 1) as usize;
                match die(3) {
                    0 if i < lines.len() => drop(lines.remove(i)),
                    1 if i < lines.len() => lines[i] = lines[i].replace("at", "from"),
                    _ => lines
                        .insert(i, format!("{{ \"id\": \"c{}\", \"at\": {} }}", die(6), die(50))),
                }
            }
            there(&old, &lines.join("\n"));
        }
    }
}
