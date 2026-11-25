//! Fuzzy matching for the command palette: the query's characters must
//! appear in order; consecutive runs, word starts and an early first match
//! score higher.

/// A match's score (higher is better) and the matched character positions
/// in `text` (char indices, for highlighting). `None` when it does not match.
pub fn fuzzy_match(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let query: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).collect();
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let query: Vec<char> = query.iter().map(|c| c.to_ascii_lowercase()).collect();

    // Best score for matching query[..=qi] with query[qi] at text position ti.
    // Small inputs (titles), so a simple O(q·t²) DP is plenty.
    let n = chars.len();
    let mut best: Vec<Vec<Option<(i32, usize)>>> = vec![vec![None; n]; query.len()];
    for (qi, &qc) in query.iter().enumerate() {
        for ti in 0..n {
            if lower[ti] != qc {
                continue;
            }
            let bonus = char_bonus(&chars, ti);
            if qi == 0 {
                // Earlier first matches are better; a match at 0 is best.
                let lead = -(ti.min(20) as i32);
                best[qi][ti] = Some((16 + bonus + lead, usize::MAX));
                continue;
            }
            let mut pick: Option<(i32, usize)> = None;
            for (prev, cell) in best[qi - 1].iter().enumerate().take(ti) {
                let Some((score, _)) = *cell else { continue };
                let gap = ti - prev - 1;
                let step = if gap == 0 { 16 + 8 } else { 16 - (gap.min(12) as i32) };
                let total = score + step + bonus;
                if pick.is_none_or(|(s, _)| total > s) {
                    pick = Some((total, prev));
                }
            }
            best[qi][ti] = pick;
        }
    }
    let last = query.len() - 1;
    let (end, (score, _)) = best[last]
        .iter()
        .enumerate()
        .filter_map(|(ti, cell)| cell.map(|c| (ti, c)))
        .max_by_key(|(ti, (score, _))| (*score, std::cmp::Reverse(*ti)))?;
    // Walk back for the positions.
    let mut positions = vec![end];
    let mut at = end;
    for qi in (1..=last).rev() {
        let (_, prev) = best[qi][at]?;
        positions.push(prev);
        at = prev;
    }
    positions.reverse();
    // Exact (case-insensitive) prefix and whole-text matches float to the top.
    let lower_text: String = lower.iter().collect();
    let lower_query: String = query.iter().collect();
    let mut score = score;
    if lower_text == lower_query {
        score += 100;
    } else if lower_text.starts_with(&lower_query) {
        score += 40;
    }
    // Among equal matches, shorter texts win.
    score -= (n.min(80) / 8) as i32;
    Some((score, positions))
}

/// Extra points for a match at a word start or a lower→upper case change.
fn char_bonus(chars: &[char], at: usize) -> i32 {
    if at == 0 {
        return 12;
    }
    let prev = chars[at - 1];
    let here = chars[at];
    if !prev.is_alphanumeric() {
        10
    } else if prev.is_lowercase() && here.is_uppercase() {
        8
    } else {
        0
    }
}

/// Indices of `items` that match `query`, best first (stable for ties).
pub fn rank<'a>(query: &str, items: impl IntoIterator<Item = &'a str>) -> Vec<(usize, i32)> {
    let mut scored: Vec<(usize, i32)> = items
        .into_iter()
        .enumerate()
        .filter_map(|(ix, text)| fuzzy_match(query, text).map(|(score, _)| (ix, score)))
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(query: &str, items: &[&str]) -> Vec<String> {
        rank(query, items.iter().copied())
            .into_iter()
            .map(|(ix, _)| items[ix].to_string())
            .collect()
    }

    #[test]
    fn characters_must_appear_in_order() {
        assert!(fuzzy_match("nc", "New chat").is_some());
        assert!(fuzzy_match("cn", "New chat").is_none());
        assert!(fuzzy_match("xyz", "New chat").is_none());
        assert_eq!(fuzzy_match("", "anything").map(|m| m.0), Some(0));
        assert_eq!(fuzzy_match("nc", "New chat").unwrap().1, vec![0, 4]);
    }

    #[test]
    fn word_starts_and_runs_beat_scattered_letters() {
        assert_eq!(
            order(
                "term",
                &["Settings: Permissions", "Toggle pane: Terminal", "Settings: Terminal"]
            ),
            ["Settings: Terminal", "Toggle pane: Terminal", "Settings: Permissions"]
        );
        assert_eq!(order("mc", &["Command palette", "Mission Control"]), ["Mission Control"]);
        assert_eq!(order("set", &["Reset layout", "Settings"]), ["Settings", "Reset layout"]);
    }

    #[test]
    fn exact_and_prefix_matches_come_first() {
        assert_eq!(
            order("mars", &["Mars 2", "Marsupial notes", "Mars"]),
            ["Mars", "Mars 2", "Marsupial notes"]
        );
        assert_eq!(order("NEW", &["Renew token", "New project"]), ["New project", "Renew token"]);
    }

    #[test]
    fn camel_case_humps_count_as_word_starts() {
        let (hump, _) = fuzzy_match("bo", "BhippiOS").unwrap();
        let (middle, _) = fuzzy_match("bo", "Bbbbbbo").unwrap();
        assert!(hump > middle);
    }
}
