//! Reads what an agent says at the end of a quality pass, and what a fresh
//! reviewer answers. Agents do not always keep to the format, so everything
//! is optional: what cannot be read is left as it was.

use bhippi_protocol::qp::NOTHING_LEFT;

use super::Check;
use super::guides::Kind;

/// The end of a pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PassReply {
    pub kind: Option<Kind>,
    /// The benchmark as the agent now sees it; empty when it gave none.
    pub checks: Vec<Check>,
    /// It would change nothing more.
    pub nothing_left: bool,
}

/// Most checks kept (an agent may write a longer list).
const CHECKS_MAX: usize = 12;
/// Most points of a review passed on, and their length.
const POINTS_MAX: usize = 5;
const POINT_CHARS: usize = 260;

/// The line without list marks, quotes and bold signs at its ends.
fn bare(line: &str) -> &str {
    line.trim().trim_matches(|c: char| matches!(c, '*' | '_' | '`' | '#' | '>' | '"' | ' '))
}

/// A ticked or open box: `- [x] text`, `1. [ ] text`, `[X] text`.
fn check(line: &str) -> Option<Check> {
    let t = line.trim_start().trim_start_matches(|c: char| {
        c.is_ascii_digit() || matches!(c, '-' | '*' | '+' | '.' | ')' | ' ')
    });
    let rest = t.strip_prefix('[')?;
    let (mark, text) = rest.split_once(']')?;
    let met = match mark.trim() {
        "x" | "X" | "✓" | "✔" | "✅" => true,
        "" => false,
        _ => return None,
    };
    // "[x](link)" is no box.
    if text.starts_with('(') {
        return None;
    }
    // The proof after the check is for the reader, not for the next pass.
    let text = text.split(" · ").next().unwrap_or(text);
    let text = bare(text).trim_end_matches(':').to_string();
    (!text.is_empty()).then_some(Check { text, met })
}

/// Whether one of the last lines says that nothing is left to improve.
fn says_nothing_left(reply: &str) -> bool {
    let wanted = NOTHING_LEFT.to_lowercase();
    reply
        .lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(3)
        .any(|l| bare(l).to_lowercase().starts_with(&wanted))
}

/// Reads a pass's reply.
pub fn read_pass(reply: &str) -> PassReply {
    let lines: Vec<&str> = reply.lines().collect();
    let heading = |word: &str| {
        lines.iter().rposition(|l| bare(l).to_lowercase().starts_with(word) && check(l).is_none())
    };
    let kind = heading("kind").and_then(|i| {
        let line = bare(lines[i]);
        Kind::read(line.split_once(':').map_or("", |(_, k)| k))
    });
    // The boxes under the last "Benchmark" heading; without one, the last
    // list of boxes in the reply.
    let boxes = |from: usize| {
        let mut out: Vec<Check> = Vec::new();
        for line in &lines[from..] {
            match check(line) {
                Some(found) => out.push(found),
                // The list ends at the first line of other text (a check's
                // own second line is indented).
                None if !out.is_empty() && !line.trim().is_empty() && !line.starts_with(' ') => {
                    break;
                }
                None => {}
            }
        }
        out
    };
    let mut checks = heading("benchmark").map(|i| boxes(i + 1)).unwrap_or_default();
    if checks.is_empty() {
        let last = lines.iter().rposition(|l| check(l).is_some());
        let first = last.map(|last| {
            (0..=last)
                .rev()
                .take_while(|i| check(lines[*i]).is_some() || lines[*i].trim().is_empty())
                .last()
                .unwrap_or(last)
        });
        checks = first.map(boxes).unwrap_or_default();
    }
    checks.truncate(CHECKS_MAX);
    // An open box contradicts "nothing left".
    let nothing_left = says_nothing_left(reply) && checks.iter().all(|c| c.met);
    PassReply { kind, checks, nothing_left }
}

/// What a fresh reviewer found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Review {
    /// The weakest points, the worst first.
    pub points: Vec<String>,
    pub nothing_left: bool,
}

/// Reads a reviewer's answer: its numbered (or dashed) points.
pub fn read_review(reply: &str) -> Review {
    let mut points = Vec::new();
    for line in reply.lines() {
        let t = line.trim();
        let marked = t.starts_with(['-', '*', '•'])
            || t.split_once(['.', ')']).is_some_and(|(n, _)| {
                !n.is_empty() && n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit())
            });
        if !marked {
            continue;
        }
        let text = t.trim_start_matches(|c: char| {
            c.is_ascii_digit() || matches!(c, '-' | '*' | '•' | '.' | ')' | ' ')
        });
        let text = text.replace("**", "");
        let text = text.trim();
        if text.is_empty() || text.to_lowercase().starts_with("weakest points") {
            continue;
        }
        points.push(text.chars().take(POINT_CHARS).collect());
        if points.len() == POINTS_MAX {
            break;
        }
    }
    let nothing_left = points.is_empty() && says_nothing_left(reply);
    if points.is_empty() && !nothing_left {
        // No list at all: its words as they are, shortened.
        let words = reply.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.is_empty() {
            points.push(words.chars().take(POINT_CHARS * 2).collect());
        }
    }
    Review { points, nothing_left }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_reply_gives_kind_and_checks() {
        let reply = "I rendered it from three sides.\n\n\
                     Kind: 3D object\n\
                     Benchmark:\n\
                     - [x] Reads as an oak chair · `front.png`\n\
                     - [ ] **Wood grain follows each board** · one flat colour now\n\
                     1. [X] Legs touch the floor\n";
        let read = read_pass(reply);
        assert_eq!(read.kind, Some(Kind::Object));
        let checks: Vec<(&str, bool)> =
            read.checks.iter().map(|c| (c.text.as_str(), c.met)).collect();
        assert_eq!(
            checks,
            [
                ("Reads as an oak chair", true),
                ("Wood grain follows each board", false),
                ("Legs touch the floor", true),
            ]
        );
        assert!(!read.nothing_left);
    }

    #[test]
    fn headings_may_be_bold_and_other_lists_do_not_count() {
        let reply = "## Todo\n- [x] Read the files\n- [x] Fix it\n\n\
                     **Kind:** Game UI\n\n### Benchmark\n\n- [ ] Text is readable\n  at 320 px\n\
                     - [x] One accent colour\n\nI went on with the menu.\n- [ ] later";
        let read = read_pass(reply);
        assert_eq!(read.kind, Some(Kind::Ui));
        assert_eq!(read.checks.len(), 2, "{:?}", read.checks);
        assert_eq!(read.checks[0], Check { text: "Text is readable".into(), met: false });
    }

    #[test]
    fn without_a_heading_the_last_boxes_are_the_benchmark() {
        let reply = "Plan\n- [x] a\n- [x] b\n\nResult so far:\n- [x] c\n- [ ] d\n\nMore soon.";
        let checks = read_pass(reply).checks;
        assert_eq!(checks.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["c", "d"]);
        assert_eq!(read_pass("Done. See [x](https://a.b).").checks, []);
    }

    #[test]
    fn nothing_left_counts_only_with_every_box_ticked() {
        let met = "Benchmark:\n- [x] a\n- [x] b\n\n**Nothing left to improve**";
        assert!(read_pass(met).nothing_left);
        assert!(read_pass("Nothing left to improve.").nothing_left);
        let open = "Benchmark:\n- [x] a\n- [ ] b\n\nNothing left to improve";
        assert!(!read_pass(open).nothing_left);
        // Said on the way, not as the verdict.
        let early =
            "Nothing left to improve in the header.\n\nSo I did\nthe footer\nand the\nmenu.";
        assert!(!read_pass(early).nothing_left);
    }

    #[test]
    fn a_review_gives_its_points_worst_first() {
        let reply = "Weakest points:\n1. Legs · too thin · make them 40 mm\n\
                     2. **Seat** · flat · add a hollow\n- Back · floats 3 mm\n";
        let review = read_review(reply);
        assert_eq!(
            review.points,
            [
                "Legs · too thin · make them 40 mm",
                "Seat · flat · add a hollow",
                "Back · floats 3 mm"
            ]
        );
        assert!(!review.nothing_left);
        let many = (1..9).map(|n| format!("{n}. point {n}")).collect::<Vec<_>>().join("\n");
        assert_eq!(read_review(&many).points.len(), POINTS_MAX);
    }

    #[test]
    fn a_review_may_find_nothing_or_ignore_the_format() {
        let content = read_review("I looked at all of it.\n\nNothing left to improve");
        assert!(content.nothing_left && content.points.is_empty());
        let prose = read_review("The seat looks like plastic because its shine is even.");
        assert_eq!(prose.points.len(), 1);
        assert!(!prose.nothing_left);
        assert_eq!(read_review("  "), Review::default());
    }
}
