//! Subtitles as text: `.srt` and `.vtt` in and out, a script cut into lines
//! that can be read in time, and the times of words.

use crate::doc::Word;
use crate::doc::tidy;

/// At most this many letters in a row, two rows for one subtitle.
pub const ROW: usize = 42;
/// This many letters a second can be read without hurry.
pub const PACE: f64 = 17.0;
/// Shorter than this nobody can read anything.
pub const LEAST: f64 = 1.0;
/// Longer than this one line stands too long.
pub const MOST: f64 = 7.0;

/// One subtitle with its times in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub from: f64,
    pub to: f64,
    pub text: String,
}

/// Reads `.srt` or `.vtt`. The error names the line.
pub fn read(text: &str) -> Result<Vec<Line>, String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let rows: Vec<&str> = text.lines().collect();
    let mut out: Vec<Line> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let Some((a, b)) = rows[i].split_once("-->") else {
            i += 1;
            continue;
        };
        let to = b.split_whitespace().next().unwrap_or("");
        let (Some(from), Some(to)) = (clock(a), clock(to)) else {
            return Err(format!("Line {}: \"{}\" is not a time", i + 1, rows[i].trim()));
        };
        i += 1;
        let mut words: Vec<String> = Vec::new();
        while i < rows.len() && !rows[i].trim().is_empty() && !rows[i].contains("-->") {
            words.push(plain(rows[i]));
            i += 1;
        }
        // A number that belongs to the next one, where an empty line is missing.
        if rows.get(i).is_some_and(|r| r.contains("-->"))
            && words.last().is_some_and(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()))
        {
            words.pop();
        }
        words.retain(|w| !w.is_empty());
        if to > from && !words.is_empty() {
            out.push(Line { from, to, text: words.join("\n") });
        }
    }
    if out.is_empty() {
        return Err(
            "There is no subtitle with a time in it, such as 00:00:01,000 --> 00:00:03,500".into(),
        );
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    Ok(out)
}

/// `00:01:02,500`, `01:02.500`.
fn clock(t: &str) -> Option<f64> {
    let t = t.trim().replace(',', ".");
    let parts: Vec<&str> = t.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut s = 0.0;
    for p in parts {
        let v: f64 = p.trim().parse().ok()?;
        if !(0.0..1e6).contains(&v) {
            return None;
        }
        s = s * 60.0 + v;
    }
    Some(s)
}

/// Marks inside a line that are not words: `<i>`, `<v Ada>`, `<00:12.500>`.
const TAGS: &[&str] = &["i", "b", "u", "s", "font", "v", "c", "lang", "ruby", "rt"];

/// Without `<i>` and `{\an8}`. `<salt>` is a word like any other.
fn plain(row: &str) -> String {
    let mut out = String::with_capacity(row.len());
    let mut rest = row;
    while let Some(i) = rest.find(['<', '{']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(if rest.starts_with('<') { '>' } else { '}' });
        let mark = end.map_or("", |e| &rest[1..e]);
        let name = mark.trim_start_matches('/').split([' ', '.', '\t']).next().unwrap_or("");
        let goes = if rest.starts_with('<') {
            TAGS.iter().any(|t| t.eq_ignore_ascii_case(name)) || clock(mark).is_some()
        } else {
            mark.starts_with('\\')
        };
        match end {
            Some(e) if goes => rest = &rest[e + 1..],
            _ => {
                out.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ");
    out.replace("&amp;", "&").trim().to_string()
}

fn stamp(s: f64, comma: char) -> String {
    let ms = (s.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}{comma}{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

pub fn srt(lines: &[Line]) -> String {
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        let (a, b) = (stamp(l.from, ','), stamp(l.to, ','));
        out.push_str(&format!("{}\n{a} --> {b}\n{}\n\n", i + 1, l.text.trim()));
    }
    out
}

pub fn vtt(lines: &[Line]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for l in lines {
        let (a, b) = (stamp(l.from, '.'), stamp(l.to, '.'));
        let text = l.text.trim().replace('&', "&amp;").replace('<', "&lt;");
        out.push_str(&format!("{a} --> {b}\n{text}\n\n"));
    }
    out
}

/// How long a text has to stand to be read, in seconds.
pub fn reading(text: &str) -> f64 {
    let n = text.split_whitespace().map(|w| w.chars().count() + 1).sum::<usize>();
    (n as f64 / PACE + 0.4).clamp(LEAST, MOST)
}

/// Cuts a script into subtitles: at the end of a line, else of a sentence,
/// else at a comma, else between two words. None has more than two rows.
pub fn cut(script: &str) -> Vec<String> {
    let most = ROW * 2;
    let mut out = Vec::new();
    for row in script.lines() {
        let words: Vec<&str> = row.split_whitespace().collect();
        let mut from = 0;
        while from < words.len() {
            let mut n = 0;
            let mut fits = from;
            let (mut stop, mut comma) = (None, None);
            for (i, w) in words.iter().enumerate().skip(from) {
                n += w.chars().count() + usize::from(i > from);
                if n > most && i > from {
                    break;
                }
                fits = i + 1;
                let end = w.trim_end_matches(['"', '\'', ')', '”', '’', '»']);
                if end.ends_with(['.', '!', '?', '…', '。', '！', '？']) {
                    // A short sentence takes the next one along.
                    stop = Some(i + 1);
                    if n >= 12 {
                        break;
                    }
                } else if end.ends_with([',', ';', ':', '–', '—']) && n >= 20 {
                    comma = Some(i + 1);
                }
            }
            let to = match (stop, comma) {
                (Some(s), _) => s,
                _ if fits == words.len() => fits,
                (None, Some(c)) => c,
                _ => {
                    // No single word is left over for the next one.
                    if words.len() - fits == 1 && fits - from > 2 { fits - 1 } else { fits }
                }
            };
            out.push(words[from..to].join(" "));
            from = to;
        }
    }
    out
}

/// A text in two rows of about the same length, when it is too long for one.
pub fn rows(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let one = words.join(" ");
    let all = one.chars().count();
    if all <= ROW || words.len() < 2 {
        return one;
    }
    let mut best = (usize::MAX, 1);
    let mut n = 0;
    for (i, w) in words.iter().enumerate().take(words.len() - 1) {
        n += w.chars().count() + usize::from(i > 0);
        let rest = all - n - 1;
        // The lower row may be a little longer, and a comma is a good place.
        let mut cost = n.max(rest) * 2 + usize::from(n > rest);
        if w.ends_with([',', ';', ':', '.', '!', '?']) {
            cost = cost.saturating_sub(10);
        }
        if cost < best.0 {
            best = (cost, i + 1);
        }
    }
    format!("{}\n{}", words[..best.1].join(" "), words[best.1..].join(" "))
}

/// Times for texts that are said one after the other between two moments:
/// each as long as it takes, with a short breath between sentences.
pub fn spread(texts: &[String], from: f64, to: Option<f64>) -> Vec<Line> {
    let need: Vec<f64> = texts.iter().map(|t| reading(t)).collect();
    let all: f64 = need.iter().sum();
    let k = match to {
        Some(to) if to > from && all > 0.0 => (to - from) / all,
        _ => 1.0,
    };
    let mut at = from;
    let mut out = Vec::with_capacity(texts.len());
    for (t, n) in texts.iter().zip(need) {
        out.push(Line { from: at, to: at + n * k, text: t.clone() });
        at += n * k;
    }
    out
}

/// Times for the words of one line, by how long each word is. A breath after
/// a comma, a longer one after a sentence.
pub fn words(text: &str, seconds: f64) -> Vec<Word> {
    let list: Vec<&str> = text.split_whitespace().collect();
    let cost = |w: &str| {
        let n = w.chars().filter(|c| c.is_alphanumeric()).count().max(1) as f64 + 1.5;
        match w.chars().last() {
            Some('.' | '!' | '?' | '…') => n + 3.0,
            Some(',' | ';' | ':') => n + 1.5,
            _ => n,
        }
    };
    let all: f64 = list.iter().map(|w| cost(w)).sum();
    let mut at = 0.0;
    list.into_iter()
        .map(|w| {
            let word = Word { text: w.into(), at: tidy(at / all.max(1e-9) * seconds) };
            at += cost(w);
            word
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_and_vtt_come_back_the_same() {
        let l = vec![
            Line { from: 1.0, to: 3.5, text: "There is a lake\nthat no map shows.".into() },
            Line { from: 3661.25, to: 3662.0, text: "Tea & <salt>".into() },
        ];
        assert_eq!(read(&srt(&l)).unwrap(), l);
        assert_eq!(read(&vtt(&l)).unwrap(), l);
        assert!(srt(&l).starts_with("1\n00:00:01,000 --> 00:00:03,500\nThere is a lake\n"));
    }

    #[test]
    fn odd_files_are_read_too() {
        let t = "\u{feff}WEBVTT - made by hand\r\n\r\nNOTE nothing\r\n\r\nintro\r\n00:01.500 --> 00:02.500 align:start\r\n<v Ada><i>Hello</i> there\r\n\r\n2\r\n00:00:03,000 --> 00:00:03,000\r\nno time\r\n3\r\n00:00:04,000 --> 00:00:05,000\r\n{\\an8}Up 4 < 5\r\n4\r\n00:00:06,000 --> 00:00:07,000\r\n7\r\n";
        let l = read(t).unwrap();
        let got: Vec<(f64, &str)> = l.iter().map(|l| (l.from, l.text.as_str())).collect();
        assert_eq!(got, [(1.5, "Hello there"), (4.0, "Up 4 < 5"), (6.0, "7")]);
        assert!(read("just words").is_err());
        assert!(read("1\n00:xx --> 00:02\nx").unwrap_err().starts_with("Line 2"));
    }

    #[test]
    fn a_script_becomes_lines_that_can_be_read() {
        let l = cut(
            "There is a lake that no map shows. You reach it at dusk, by canoe, when the wind has gone to sleep and the water is a mirror. Yes. Go.\nStay as long as you like.",
        );
        assert_eq!(l[0], "There is a lake that no map shows.");
        assert_eq!(l.last().unwrap(), "Stay as long as you like.");
        for t in &l {
            assert!(t.chars().count() <= ROW * 2, "{t}");
            for r in rows(t).lines() {
                assert!(r.chars().count() <= ROW + 6, "{r}");
            }
        }
        assert_eq!(l.concat().matches(char::is_alphabetic).count(), {
            let all = "There is a lake that no map shows. You reach it at dusk, by canoe, when the wind has gone to sleep and the water is a mirror. Yes. Go.Stay as long as you like.";
            all.matches(char::is_alphabetic).count()
        });
        assert!(l.iter().any(|t| t == "Yes. Go."), "{l:?}");
        let long = "a".repeat(200);
        assert_eq!(cut(&long), [&*long]);
        assert_eq!(rows(&long), long);
        assert!(cut("  \n ").is_empty());
    }

    #[test]
    fn times_are_spread_by_length() {
        let t = ["Hi.".to_string(), "A much longer sentence than that one was.".to_string()];
        let l = spread(&t, 2.0, None);
        assert_eq!((l[0].from, l[0].to - l[0].from), (2.0, LEAST));
        assert!(l[1].to - l[1].from > 2.0 && l[1].from == l[0].to);
        let l = spread(&t, 0.0, Some(10.0));
        assert!((l[1].to - 10.0).abs() < 1e-9);
        let w = words("One, two three.", 3.0);
        assert_eq!(w.len(), 3);
        assert!(w[0].at == 0.0 && w[1].at > w[2].at - w[1].at && w[2].at < 3.0);
    }
}
