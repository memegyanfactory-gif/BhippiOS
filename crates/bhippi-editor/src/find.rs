//! Find and replace in one file, and find in files across a folder
//! (walked like ripgrep: .gitignore respected, hidden and binary files skipped).

use std::ops::Range;
use std::path::Path;

use regex::{Regex, RegexBuilder};

/// Most matches highlighted in one file.
pub const MAX_MATCHES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// The query as a regex (literal text is escaped).
pub fn build_regex(query: &str, opts: FindOptions) -> Result<Regex, String> {
    let mut pattern = if opts.regex { query.to_string() } else { regex::escape(query) };
    if opts.whole_word {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    RegexBuilder::new(&pattern)
        .case_insensitive(!opts.case_sensitive)
        .multi_line(true)
        .build()
        .map_err(|e| match e {
            regex::Error::Syntax(s) => s.lines().last().unwrap_or("Invalid pattern").to_string(),
            other => other.to_string(),
        })
}

/// Byte ranges of every (non-empty) match.
pub fn find_all(text: &str, query: &str, opts: FindOptions) -> Result<Vec<Range<usize>>, String> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let re = build_regex(query, opts)?;
    Ok(re.find_iter(text).filter(|m| !m.is_empty()).take(MAX_MATCHES).map(|m| m.range()).collect())
}

/// The replacement for the match at `range` (`$1`, `${name}` expand in
/// regex mode; literal otherwise).
pub fn replacement_for(
    text: &str,
    range: Range<usize>,
    query: &str,
    replace: &str,
    opts: FindOptions,
) -> String {
    if !opts.regex {
        return replace.to_string();
    }
    let Ok(re) = build_regex(query, opts) else { return replace.to_string() };
    // Match again at the same spot so look-arounds see the full text.
    match re.captures_at(text, range.start) {
        Some(caps) if caps.get(0).is_some_and(|m| m.start() == range.start) => {
            let mut out = String::new();
            caps.expand(replace, &mut out);
            out
        }
        _ => replace.to_string(),
    }
}

/// Every match's byte range and its replacement.
pub fn replace_all(
    text: &str,
    query: &str,
    replace: &str,
    opts: FindOptions,
) -> Result<Vec<(Range<usize>, String)>, String> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let re = build_regex(query, opts)?;
    Ok(re
        .captures_iter(text)
        .filter_map(|caps| {
            let m = caps.get(0)?;
            if m.is_empty() {
                return None;
            }
            let with = if opts.regex {
                let mut out = String::new();
                caps.expand(replace, &mut out);
                out
            } else {
                replace.to_string()
            };
            Some((m.range(), with))
        })
        .collect())
}

/// One line that matched in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMatch {
    /// 0-based line.
    pub line: usize,
    /// The line's text (cut to a sensible length).
    pub text: String,
    /// Byte ranges of the matches within `text`.
    pub ranges: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMatches {
    /// Relative path with `/` separators.
    pub path: String,
    pub lines: Vec<LineMatch>,
}

/// Results of a search across a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchResults {
    pub files: Vec<FileMatches>,
    pub total: usize,
    /// Stopped early at the match limit.
    pub truncated: bool,
}

/// Searches every text file under `root`. Stops at `limit` matches.
pub fn search_files(
    root: &Path,
    query: &str,
    opts: FindOptions,
    limit: usize,
) -> Result<SearchResults, String> {
    let re = build_regex(query, opts)?;
    let mut results = SearchResults::default();
    if query.is_empty() {
        return Ok(results);
    }
    let walker = ignore::WalkBuilder::new(root)
        .hidden(true)
        .git_ignore(true)
        .git_exclude(true)
        .require_git(false)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(name.as_ref(), "node_modules" | "target" | ".git")
        })
        .build();
    let mut paths: Vec<std::path::PathBuf> = walker
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(|e| e.into_path())
        .collect();
    paths.sort();
    for path in paths {
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        if meta.len() > crate::textfile::LARGE_FILE as u64 {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Ok(decoded) = crate::textfile::decode(&bytes) else { continue };
        let text = decoded.text;
        let mut lines = Vec::new();
        let mut line_starts = vec![0];
        line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let mut current: Option<LineMatch> = None;
        for m in re.find_iter(&text) {
            if m.is_empty() {
                continue;
            }
            let line = line_starts.partition_point(|&s| s <= m.start()) - 1;
            let start = line_starts[line];
            let end = line_starts.get(line + 1).map_or(text.len(), |e| e - 1);
            if current.as_ref().is_none_or(|c| c.line != line) {
                lines.extend(current.take());
                let full = &text[start..end];
                current = Some(LineMatch {
                    line,
                    text: full.trim_end_matches('\r').to_string(),
                    ranges: Vec::new(),
                });
            }
            if let Some(c) = current.as_mut() {
                let s = m.start() - start;
                let e = (m.end() - start).min(c.text.len());
                if s < e {
                    c.ranges.push(s..e);
                }
            }
            results.total += 1;
            if results.total >= limit {
                results.truncated = true;
                break;
            }
        }
        lines.extend(current.take());
        if !lines.is_empty() {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let rel = rel.to_string_lossy().replace('\\', "/");
            results.files.push(FileMatches { path: rel, lines });
        }
        if results.truncated {
            break;
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(case: bool, word: bool, regex: bool) -> FindOptions {
        FindOptions { case_sensitive: case, whole_word: word, regex }
    }

    #[test]
    fn literal_case_and_word() {
        let text = "Foo foo food (foo)";
        assert_eq!(find_all(text, "foo", opts(false, false, false)).unwrap().len(), 4);
        assert_eq!(find_all(text, "foo", opts(true, false, false)).unwrap().len(), 3);
        assert_eq!(
            find_all(text, "foo", opts(false, true, false)).unwrap(),
            vec![0..3, 4..7, 14..17]
        );
        // Literal text is not a pattern.
        assert_eq!(find_all("a.b axb", "a.b", opts(false, false, false)).unwrap(), vec![0..3]);
        assert!(find_all(text, "", FindOptions::default()).unwrap().is_empty());
    }

    #[test]
    fn regex_and_replacements() {
        let text = "let a = 1;\nlet bb = 22;";
        let o = opts(true, false, true);
        assert_eq!(find_all(text, r"\d+", o).unwrap(), vec![8..9, 20..22]);
        assert!(find_all(text, "(", o).is_err());
        let all = replace_all(text, r"let (\w+)", "const $1", o).unwrap();
        assert_eq!(all[1].1, "const bb");
        assert_eq!(replacement_for(text, 0..5, r"let (\w+)", "var ${1}", o), "var a");
        // Line anchors work per line.
        assert_eq!(find_all(text, "^let", o).unwrap().len(), 2);
        let plain = replace_all("x.x", ".", "$1", opts(false, false, false)).unwrap();
        assert_eq!(plain, vec![(1..2, "$1".to_string())]);
    }

    #[test]
    fn search_in_files_respects_gitignore() {
        let dir = std::env::temp_dir().join(format!("bhippi-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("out")).unwrap();
        std::fs::write(dir.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(dir.join("src/a.rs"), "fn needle() {}\nlet x = needle;\n").unwrap();
        std::fs::write(dir.join("out/b.rs"), "needle\n").unwrap();
        std::fs::write(dir.join("c.txt"), "no match\nNEEDLE\n").unwrap();
        let r = search_files(&dir, "needle", FindOptions::default(), 100).unwrap();
        let paths: Vec<&str> = r.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["c.txt", "src/a.rs"]);
        assert_eq!(r.total, 3);
        assert_eq!(r.files[1].lines[1].line, 1);
        assert_eq!(r.files[1].lines[1].ranges, vec![8..14]);
        let r = search_files(&dir, "needle", FindOptions::default(), 2).unwrap();
        assert!(r.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
