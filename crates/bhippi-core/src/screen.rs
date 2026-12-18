//! A screener for large inputs (harness plan H3.4, plain-search version):
//! keeps only the parts of a long log or file that matter for a question,
//! by plain word search, so an agent reads tens of lines instead of
//! thousands. No model call. Whether it helps is to be measured on the
//! harness bench (H0) before anything relies on it.
//!
//! Each line scores the number of distinct query words it holds (error
//! lines score one more when the query asks about failures); the best lines
//! are kept with a little context around them, in file order, with line
//! numbers and "… N lines …" where text was left out.

/// Lines kept around each hit.
const CONTEXT: usize = 2;
/// Words too common to search for.
const STOP: [&str; 24] = [
    "the", "and", "for", "with", "that", "this", "from", "what", "why", "how", "does", "did",
    "are", "was", "were", "not", "but", "into", "when", "where", "which", "there", "their", "have",
];
/// Query words that ask about failures.
const FAILURE_WORDS: [&str; 6] = ["error", "fail", "failed", "panic", "crash", "broken"];
/// Words that mark a line as a failure.
const FAILURE_MARKS: [&str; 6] = ["error", "failed", "panicked", "fatal", "exception", "traceback"];

/// What the screener kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screened {
    /// The kept parts, with line numbers (1-based) and gaps marked.
    pub text: String,
    pub total_lines: usize,
    pub kept_lines: usize,
}

/// The query's search words, lower case.
pub fn terms(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in query.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == ':')) {
        let word = word.trim_matches(['.', ':']).to_lowercase();
        if word.chars().count() >= 3 && !STOP.contains(&word.as_str()) && !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

/// Keeps at most `max_lines` lines of `text` that best match `query`.
pub fn screen(text: &str, query: &str, max_lines: usize) -> Screened {
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let words = terms(query);
    let failures = words.iter().any(|w| FAILURE_WORDS.iter().any(|f| w.starts_with(f)));
    let mut scored: Vec<(usize, usize)> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            let lower = line.to_lowercase();
            let mut score = words.iter().filter(|w| lower.contains(w.as_str())).count();
            if failures && FAILURE_MARKS.iter().any(|m| lower.contains(m)) {
                score += 1;
            }
            (score > 0).then_some((i, score))
        })
        .collect();
    // Best first; earlier lines first among equals.
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut keep = vec![false; total];
    let mut kept = 0;
    for (i, _) in scored {
        let from = i.saturating_sub(CONTEXT);
        let to = (i + CONTEXT).min(total.saturating_sub(1));
        let new = (from..=to).filter(|j| !keep[*j]).count();
        if kept + new > max_lines {
            if kept >= max_lines {
                break;
            }
            continue;
        }
        for flag in &mut keep[from..=to] {
            *flag = true;
        }
        kept += new;
    }
    let width = total.to_string().len();
    let mut out = String::new();
    let mut skipped = 0;
    for (i, line) in lines.iter().enumerate() {
        if keep[i] {
            if skipped > 0 {
                out.push_str(&format!("… {skipped} lines …\n"));
                skipped = 0;
            }
            out.push_str(&format!("{:>width$}: {line}\n", i + 1));
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 && kept > 0 {
        out.push_str(&format!("… {skipped} lines …\n"));
    }
    Screened { text: out, total_lines: total, kept_lines: kept }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log() -> String {
        let mut text = String::new();
        for i in 0..5000 {
            text.push_str(&format!("INFO step {i} ok\n"));
            if i == 3210 {
                text.push_str("ERROR texture loader failed: missing grass.png\n");
            }
        }
        text
    }

    #[test]
    fn a_big_log_shrinks_to_the_lines_that_matter() {
        let screened = screen(&log(), "why did the texture loader fail?", 40);
        assert_eq!(screened.total_lines, 5001);
        assert!(screened.kept_lines <= 40);
        assert!(screened.text.contains("3212: ERROR texture loader failed: missing grass.png"));
        assert!(screened.text.contains("3211: INFO step 3210 ok"), "context kept");
        assert!(screened.text.starts_with("… 3209 lines …"), "{}", &screened.text[..80]);
    }

    #[test]
    fn stop_words_are_not_searched() {
        assert_eq!(
            terms("Why does the build fail in bhippi-core?"),
            ["build", "fail", "bhippi", "core"]
        );
        let screened = screen("the\nthe\nthe\n", "the", 10);
        assert_eq!(screened.kept_lines, 0);
        assert_eq!(screened.text, "");
    }

    #[test]
    fn the_budget_holds() {
        let text = "match\n".repeat(500);
        let screened = screen(&text, "match", 25);
        assert!(screened.kept_lines <= 25, "{}", screened.kept_lines);
        assert!(screened.kept_lines > 20);
    }
}
