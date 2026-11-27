//! Ctrl+P: fuzzy file matching. Every query char must appear in order;
//! matches at word starts, after `/`, and in the file name score higher.

/// A match's score (higher is better) and the matched char indices.
pub fn score(query: &str, path: &str) -> Option<(i64, Vec<usize>)> {
    let query: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).collect();
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let chars: Vec<char> = path.chars().collect();
    let name_start = path.rfind('/').map_or(0, |i| path[..=i].chars().count());
    let mut hits = Vec::with_capacity(query.len());
    let mut score = 0i64;
    let mut qi = 0;
    let mut prev: Option<usize> = None;
    for (i, &c) in chars.iter().enumerate() {
        if qi == query.len() {
            break;
        }
        if !c.eq_ignore_ascii_case(&query[qi]) && c.to_lowercase().ne(query[qi].to_lowercase()) {
            continue;
        }
        let mut s = 1;
        let before = i.checked_sub(1).map(|j| chars[j]);
        if i == 0 || matches!(before, Some('/' | '\\' | '_' | '-' | '.' | ' ')) {
            s += 8;
        } else if before.is_some_and(|b| b.is_lowercase()) && c.is_uppercase() {
            s += 6;
        }
        if prev.is_some_and(|p| p + 1 == i) {
            s += 5;
        }
        if i >= name_start {
            s += 3;
        }
        if c == query[qi] {
            s += 1;
        }
        score += s;
        hits.push(i);
        prev = Some(i);
        qi += 1;
    }
    if qi < query.len() {
        return None;
    }
    // Shorter paths and earlier first hits win ties.
    score -= chars.len() as i64 / 8;
    score -= hits[0].saturating_sub(name_start) as i64 / 4;
    Some((score, hits))
}

/// The best `limit` of `paths` for `query`, best first.
pub fn rank<'a>(query: &str, paths: &'a [String], limit: usize) -> Vec<(&'a str, Vec<usize>)> {
    let mut scored: Vec<(i64, &str, Vec<usize>)> = paths
        .iter()
        .filter_map(|p| score(query, p).map(|(s, hits)| (s, p.as_str(), hits)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.len().cmp(&b.1.len())).then(a.1.cmp(b.1)));
    scored.into_iter().take(limit).map(|(_, p, h)| (p, h)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_required() {
        assert!(score("mrs", "src/main.rs").is_some());
        assert!(score("xyz", "src/main.rs").is_none());
        assert_eq!(score("", "a").unwrap().0, 0);
    }

    #[test]
    fn file_names_and_word_starts_win() {
        let paths: Vec<String> =
            ["src/domain/model.rs", "src/main.rs", "docs/manual.md", "crates/x/src/lib.rs"]
                .into_iter()
                .map(String::from)
                .collect();
        let ranked = rank("main", &paths, 10);
        assert_eq!(ranked[0].0, "src/main.rs");
        let ranked = rank("lib", &paths, 10);
        assert_eq!(ranked[0].0, "crates/x/src/lib.rs");
        assert_eq!(rank("ma", &paths, 1).len(), 1);
    }

    #[test]
    fn case_insensitive_with_hits() {
        let (_, hits) = score("MR", "src/main.rs").unwrap();
        assert_eq!(hits, vec![4, 9]);
    }
}
