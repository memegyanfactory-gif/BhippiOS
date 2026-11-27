//! Compiler and tool output → a list of problems at file:line:col.
//! Understands rustc/cargo, tsc, eslint (stylish and unix), Python
//! tracebacks, Go, and the common `path:line:col: message` form.

use std::sync::OnceLock;

use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// As printed (relative to the build's folder, or absolute).
    pub path: String,
    /// 1-based.
    pub line: usize,
    /// 1-based; 1 when the tool gives none.
    pub col: usize,
    pub severity: Severity,
    pub message: String,
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid pattern"))
}

/// Strips ANSI colour and cursor sequences.
pub fn strip_ansi(text: &str) -> String {
    static ANSI: OnceLock<Regex> = OnceLock::new();
    re(&ANSI, r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07").replace_all(text, "").into_owned()
}

fn severity(word: &str) -> Severity {
    let w = word.to_ascii_lowercase();
    if w.starts_with("warn") {
        Severity::Warning
    } else if w.starts_with("note") || w.starts_with("info") || w.starts_with("help") {
        Severity::Info
    } else {
        Severity::Error
    }
}

/// Every problem in `output`, in order, without duplicates.
pub fn parse(output: &str) -> Vec<Problem> {
    static RUST_HEAD: OnceLock<Regex> = OnceLock::new();
    static RUST_ARROW: OnceLock<Regex> = OnceLock::new();
    static TSC_PAREN: OnceLock<Regex> = OnceLock::new();
    static TSC_PRETTY: OnceLock<Regex> = OnceLock::new();
    static ESLINT_ROW: OnceLock<Regex> = OnceLock::new();
    static PY_FRAME: OnceLock<Regex> = OnceLock::new();
    static PY_ERROR: OnceLock<Regex> = OnceLock::new();
    static GENERIC: OnceLock<Regex> = OnceLock::new();
    static PATH_LINE: OnceLock<Regex> = OnceLock::new();

    let rust_head = re(&RUST_HEAD, r"^(error|warning)(\[[A-Za-z0-9]+\])?: (.+)$");
    let rust_arrow = re(&RUST_ARROW, r"^\s*--> (.+?):(\d+):(\d+)\s*$");
    let tsc_paren =
        re(&TSC_PAREN, r"^(.+?)\((\d+),(\d+)\): (error|warning|info)( [A-Z]+\d+)?: (.+)$");
    let tsc_pretty =
        re(&TSC_PRETTY, r"^(.+?):(\d+):(\d+) - (error|warning|info)( [A-Z]+\d+)?: (.+)$");
    let eslint_row = re(&ESLINT_ROW, r"^\s+(\d+):(\d+)\s+(error|warning)\s+(.+?)(\s{2,}\S+)?$");
    let py_frame = re(&PY_FRAME, r#"^\s*File "(.+?)", line (\d+)"#);
    let py_error = re(&PY_ERROR, r"^([A-Za-z_][A-Za-z0-9_.]*(Error|Exception|Warning)): ?(.*)$");
    let generic = re(
        &GENERIC,
        r"^((?:[A-Za-z]:)?[^:\s][^:]*?\.[A-Za-z0-9]+):(\d+):(?:(\d+):?)? ?(?:(error|warning|note|info)\b:?)? ?(.*)$",
    );
    let path_line = re(&PATH_LINE, r"^((?:[A-Za-z]:[\\/]|/|\./|\.\./)?[^\s:]+\.[A-Za-z0-9]+)$");

    let text = strip_ansi(output);
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let mut out: Vec<Problem> = Vec::new();
    let mut push = |p: Problem| {
        if !out.iter().any(|q| q == &p) {
            out.push(p);
        }
    };
    // Rust: the message, then `--> file:line:col` a line or two later.
    let mut pending_rust: Option<(Severity, String)> = None;
    // eslint stylish: a file path alone, then indented `line:col severity message`.
    let mut eslint_file: Option<String> = None;
    // Python: the last `File "x", line n` before the exception line.
    let mut py_last: Option<(String, usize)> = None;

    for line in &lines {
        if let Some(c) = rust_head.captures(line) {
            let message = c[3].to_string();
            // Summaries like "aborting due to 2 previous errors" are not problems.
            if message.starts_with("aborting due to")
                || message.starts_with("could not compile")
                || message.contains("generated") && message.contains("warning")
            {
                pending_rust = None;
            } else {
                let code = c.get(2).map(|m| m.as_str()).unwrap_or("");
                pending_rust = Some((
                    severity(&c[1]),
                    format!(
                        "{message}{}",
                        if code.is_empty() { String::new() } else { format!(" {code}") }
                    ),
                ));
            }
            continue;
        }
        if let Some(c) = rust_arrow.captures(line) {
            if let Some((sev, message)) = pending_rust.take() {
                push(Problem {
                    path: c[1].to_string(),
                    line: c[2].parse().unwrap_or(1),
                    col: c[3].parse().unwrap_or(1),
                    severity: sev,
                    message,
                });
            }
            continue;
        }
        if let Some(c) = tsc_paren.captures(line).or_else(|| tsc_pretty.captures(line)) {
            let code = c.get(5).map(|m| m.as_str().trim()).unwrap_or("");
            push(Problem {
                path: c[1].trim().to_string(),
                line: c[2].parse().unwrap_or(1),
                col: c[3].parse().unwrap_or(1),
                severity: severity(&c[4]),
                message: if code.is_empty() {
                    c[6].to_string()
                } else {
                    format!("{} {code}", &c[6])
                },
            });
            continue;
        }
        if let Some(c) = py_frame.captures(line) {
            py_last = Some((c[1].to_string(), c[2].parse().unwrap_or(1)));
            continue;
        }
        if let Some((path, n)) = py_last.as_ref()
            && let Some(c) = py_error.captures(line)
        {
            let message =
                if c[3].is_empty() { c[1].to_string() } else { format!("{}: {}", &c[1], &c[3]) };
            push(Problem {
                path: path.clone(),
                line: *n,
                col: 1,
                severity: if c[1].ends_with("Warning") {
                    Severity::Warning
                } else {
                    Severity::Error
                },
                message,
            });
            py_last = None;
            continue;
        }
        if let Some(file) = eslint_file.as_ref()
            && let Some(c) = eslint_row.captures(line)
        {
            let rule = c.get(5).map(|m| m.as_str().trim()).unwrap_or("");
            push(Problem {
                path: file.clone(),
                line: c[1].parse().unwrap_or(1),
                col: c[2].parse().unwrap_or(1),
                severity: severity(&c[3]),
                message: if rule.is_empty() {
                    c[4].to_string()
                } else {
                    format!("{} ({rule})", &c[4])
                },
            });
            continue;
        }
        if path_line.is_match(line.trim()) && !line.starts_with(' ') {
            eslint_file = Some(line.trim().to_string());
            continue;
        }
        if line.trim().is_empty() {
            eslint_file = None;
        }
        if let Some(c) = generic.captures(line) {
            let path = c[1].to_string();
            // Skip URLs and times that look like paths.
            if path.contains("://") || path.starts_with("http") {
                continue;
            }
            let message = c.get(5).map_or("", |m| m.as_str()).trim().to_string();
            if message.is_empty() {
                continue;
            }
            push(Problem {
                path,
                line: c[2].parse().unwrap_or(1),
                col: c.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(1),
                severity: c.get(4).map_or(Severity::Error, |m| severity(m.as_str())),
                message,
            });
        }
    }
    out
}

/// (errors, warnings) in a list.
pub fn counts(problems: &[Problem]) -> (usize, usize) {
    let errors = problems.iter().filter(|p| p.severity == Severity::Error).count();
    let warnings = problems.iter().filter(|p| p.severity == Severity::Warning).count();
    (errors, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rustc_and_cargo() {
        let out =
            "\x1b[0m\x1b[1m\x1b[38;5;9merror[E0425]\x1b[0m: cannot find value `x` in this scope
 --> src/main.rs:3:13
  |
3 |     let y = x + 1;
  |             ^ not found in this scope

warning: unused variable: `y`
  --> src\\lib.rs:10:9
   |
error: aborting due to 1 previous error
warning: `demo` (bin \"demo\") generated 1 warning
";
        let p = parse(out);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].path, "src/main.rs");
        assert_eq!((p[0].line, p[0].col), (3, 13));
        assert_eq!(p[0].severity, Severity::Error);
        assert_eq!(p[0].message, "cannot find value `x` in this scope [E0425]");
        assert_eq!(p[1].severity, Severity::Warning);
        assert_eq!(p[1].path, "src\\lib.rs");
        assert_eq!(counts(&p), (1, 1));
    }

    #[test]
    fn typescript() {
        let out =
            "src/app.ts(12,5): error TS2322: Type 'string' is not assignable to type 'number'.
src/b.tsx:3:1 - warning TS6133: 'x' is declared but never read.
";
        let p = parse(out);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].path.as_str(), p[0].line, p[0].col), ("src/app.ts", 12, 5));
        assert_eq!(p[0].message, "Type 'string' is not assignable to type 'number'. TS2322");
        assert_eq!((p[1].path.as_str(), p[1].severity), ("src/b.tsx", Severity::Warning));
    }

    #[test]
    fn eslint_stylish_and_unix() {
        let out = "
C:\\work\\app\\src\\index.js
  1:10  error    'foo' is defined but never used  no-unused-vars
  4:1   warning  Unexpected console statement     no-console

✖ 2 problems (1 error, 1 warning)
src/x.js:7:3: Missing semicolon. [Error/semi]
";
        let p = parse(out);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].path, "C:\\work\\app\\src\\index.js");
        assert_eq!((p[0].line, p[0].col), (1, 10));
        assert_eq!(p[0].message, "'foo' is defined but never used (no-unused-vars)");
        assert_eq!(p[1].severity, Severity::Warning);
        assert_eq!((p[2].path.as_str(), p[2].line, p[2].col), ("src/x.js", 7, 3));
    }

    #[test]
    fn python_tracebacks() {
        let out = r#"Traceback (most recent call last):
  File "C:\proj\main.py", line 8, in <module>
    run()
  File "C:\proj\lib\util.py", line 3, in run
    return x
NameError: name 'x' is not defined
"#;
        let p = parse(out);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].path, r"C:\proj\lib\util.py");
        assert_eq!(p[0].line, 3);
        assert_eq!(p[0].message, "NameError: name 'x' is not defined");
        let syntax =
            "  File \"app.py\", line 2\n    def (\n        ^\nSyntaxError: invalid syntax\n";
        let p = parse(syntax);
        assert_eq!((p[0].path.as_str(), p[0].line), ("app.py", 2));
    }

    #[test]
    fn go_and_gcc() {
        let out =
            "# demo\n./main.go:12:5: undefined: foo\nmain.c:3:1: warning: implicit declaration\n";
        let p = parse(out);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].path.as_str(), p[0].line, p[0].col), ("./main.go", 12, 5));
        assert_eq!(p[0].message, "undefined: foo");
        assert_eq!(p[1].severity, Severity::Warning);
        assert_eq!(p[1].message, "implicit declaration");
    }

    #[test]
    fn noise_is_ignored() {
        let out = "   Compiling demo v0.1.0\n    Finished `dev` profile in 0.5s\nListening on http://localhost:3000\n12:30:45 started\n";
        assert!(parse(out).is_empty());
    }
}
