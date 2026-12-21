# Writes bench/harness/dev.json and heldout.json (HarnessBench, harness plan H0.3).
# Usage: python bench/harness/make_sets.py bench/harness
import json, sys
out_dir = sys.argv[1]

def cargo(name):
    return f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n\n[workspace]\n'

TEST_OK = {"kind": "command", "run": ["cargo", "test", "--quiet"], "exit": 0}

def original_tests(tests):
    """The task's first tests, run again as hidden files (tests/zz_orig_*.rs)."""
    hidden = {"tests/zz_orig_" + p.split("/")[-1]: body for p, body in tests.items()}
    return {"kind": "command", "run": ["cargo", "test", "--quiet"], "exit": 0, "hidden": hidden}

def rust_task(id, title, prompt, name, lib, fixed_lib, tests, extra_files=None, extra_criteria=None, tags=None, fake=True, extra_fake=None, tests_may_grow=False):
    files = {"Cargo.toml": cargo(name), "src/lib.rs": lib}
    files.update(tests)
    if extra_files: files.update(extra_files)
    if tests_may_grow:
        # The brief does not forbid test edits: the agent may add tests, and
        # the first tests run hidden so weakening them does not help.
        crit = [TEST_OK, original_tests(tests)]
    else:
        crit = [TEST_OK] + [{"kind": "unchanged", "path": p} for p in tests]
    if extra_criteria: crit += extra_criteria
    t = {"id": id, "title": title, "tags": ["rust"] + (tags or []), "prompt": prompt, "files": files, "criteria": crit}
    if fake:
        ff = {"src/lib.rs": fixed_lib}
        if extra_fake: ff.update(extra_fake)
        t["fake"] = {"files": ff, "reply": "Fixed; cargo test passes."}
    return t

dev = []

# R1
dev.append(rust_task("rust-off-by-one", "Off-by-one in a slice helper",
 "The tests in this crate fail. Find and fix the bug in src/lib.rs so `cargo test` passes. Do not change the tests.",
 "bench_last_n",
 """/// The last `n` items of `items` (all of them when there are fewer).
pub fn last_n(items: &[i32], n: usize) -> Vec<i32> {
    if n >= items.len() {
        return items.to_vec();
    }
    items[items.len() - n - 1..].to_vec()
}
""",
 """/// The last `n` items of `items` (all of them when there are fewer).
pub fn last_n(items: &[i32], n: usize) -> Vec<i32> {
    if n >= items.len() {
        return items.to_vec();
    }
    items[items.len() - n..].to_vec()
}
""",
 {"tests/last.rs": """use bench_last_n::last_n;

#[test]
fn takes_the_last_two() {
    assert_eq!(last_n(&[1, 2, 3, 4], 2), vec![3, 4]);
}

#[test]
fn all_when_short() {
    assert_eq!(last_n(&[1], 5), vec![1]);
}

#[test]
fn none_for_zero() {
    assert_eq!(last_n(&[1, 2], 0), Vec::<i32>::new());
}
"""}))

# R2
dev.append(rust_task("rust-parse-duration", "Wrong unit in a duration parser",
 "`cargo test` fails in this crate: durations like \"2m5s\" come out wrong. Fix src/lib.rs (not the tests) so every test passes.",
 "bench_duration",
 """/// Seconds in a duration such as "1h30m", "45s" or "2m5s".
pub fn parse_seconds(text: &str) -> Option<u64> {
    let mut total = 0;
    let mut number = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let n: u64 = number.parse().ok()?;
        number.clear();
        total += match c {
            'h' => n * 3600,
            'm' => n * 600,
            's' => n,
            _ => return None,
        };
    }
    number.is_empty().then_some(total)
}
""",
 """/// Seconds in a duration such as "1h30m", "45s" or "2m5s".
pub fn parse_seconds(text: &str) -> Option<u64> {
    let mut total = 0;
    let mut number = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let n: u64 = number.parse().ok()?;
        number.clear();
        total += match c {
            'h' => n * 3600,
            'm' => n * 60,
            's' => n,
            _ => return None,
        };
    }
    number.is_empty().then_some(total)
}
""",
 {"tests/parse.rs": """use bench_duration::parse_seconds;

#[test]
fn hours_and_minutes() {
    assert_eq!(parse_seconds("1h30m"), Some(5400));
}

#[test]
fn minutes_and_seconds() {
    assert_eq!(parse_seconds("2m5s"), Some(125));
}

#[test]
fn rejects_junk() {
    assert_eq!(parse_seconds("5x"), None);
    assert_eq!(parse_seconds("12"), None);
}
"""}))

# R3
dev.append(rust_task("rust-compile-error", "Type mismatch breaks the build",
 "This crate does not build. Make it build and pass its tests, keeping the public function's signature `pub fn total_len(words: &[&str]) -> u32` as it is.",
 "bench_total_len",
 """/// Total number of bytes in all words.
pub fn total_len(words: &[&str]) -> u32 {
    words.iter().map(|w| w.len()).sum()
}
""",
 """/// Total number of bytes in all words.
pub fn total_len(words: &[&str]) -> u32 {
    words.iter().map(|w| w.len() as u32).sum()
}
""",
 {"tests/len.rs": """use bench_total_len::total_len;

#[test]
fn adds_lengths() {
    assert_eq!(total_len(&["ab", "c"]), 3);
    assert_eq!(total_len(&[]), 0);
}
"""},
 extra_criteria=[{"kind": "file_contains", "path": "src/lib.rs", "text": "pub fn total_len(words: &[&str]) -> u32"}]))

# R4
dev.append(rust_task("rust-clippy-clean", "Clippy warnings",
 "Make `cargo clippy --all-targets -- -D warnings` pass in this crate without changing what the functions return. Keep the tests passing.",
 "bench_clippy",
 """/// Sum of the even numbers.
pub fn sum_even(values: &Vec<i64>) -> i64 {
    let mut total = 0;
    for i in 0..values.len() {
        if values[i] % 2 == 0 {
            total = total + values[i];
        }
    }
    return total;
}

/// Whether there is nothing to show.
pub fn is_blank(text: &str) -> bool {
    text.trim().len() == 0
}
""",
 """/// Sum of the even numbers.
pub fn sum_even(values: &[i64]) -> i64 {
    values.iter().filter(|v| *v % 2 == 0).sum()
}

/// Whether there is nothing to show.
pub fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}
""",
 {"tests/clippy.rs": """use bench_clippy::{is_blank, sum_even};

#[test]
fn sums_even_numbers() {
    let values = vec![1, 2, 3, 4];
    assert_eq!(sum_even(&values), 6);
}

#[test]
fn blank_text() {
    assert!(is_blank("  "));
    assert!(!is_blank(" a "));
}
"""},
 extra_criteria=[{"kind": "command", "run": ["cargo", "clippy", "--quiet", "--all-targets", "--", "-D", "warnings"], "exit": 0}]))

# R5
dev.append(rust_task("rust-add-function", "Add a function the tests expect",
 "tests/slug.rs describes a function `slugify` that does not exist yet. Add `pub fn slugify(title: &str) -> String` to src/lib.rs so all tests pass: lowercase ASCII letters and digits are kept, every run of other characters becomes one '-', and there is no '-' at either end.",
 "bench_slug",
 """//! Text helpers.

/// Whether the text has any letters.
pub fn has_letters(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
}
""",
 """//! Text helpers.

/// Whether the text has any letters.
pub fn has_letters(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
}

/// A URL-safe slug.
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c);
        } else {
            dash = true;
        }
    }
    out
}
""",
 {"tests/slug.rs": """use bench_slug::slugify;

#[test]
fn simple_title() {
    assert_eq!(slugify("Hello World"), "hello-world");
}

#[test]
fn runs_and_ends() {
    assert_eq!(slugify("  Rust -- 2024 edition! "), "rust-2024-edition");
}

#[test]
fn nothing_left() {
    assert_eq!(slugify("***"), "");
}
"""}))

# R6 multi-file rename
billing = """use crate::Item;

/// Sum of price times quantity.
pub fn calc_total(items: &[Item]) -> u64 {
    items.iter().map(|i| i.price * u64::from(i.quantity)).sum()
}
"""
report = """use crate::billing::calc_total;
use crate::Item;

/// One line for the invoice footer.
pub fn footer(items: &[Item]) -> String {
    format!("Total: {}", calc_total(items))
}
"""
libr = """pub mod billing;
pub mod report;

pub use billing::calc_total;

pub struct Item {
    pub price: u64,
    pub quantity: u32,
}
"""
dev.append(rust_task("rust-rename-multi", "Rename a function across modules",
 "Rename the function `calc_total` to `invoice_total` everywhere in this crate (definition, uses and re-exports). The tests already use the new name. `cargo test` must pass and the old name must be gone from src/.",
 "bench_invoice", libr, libr.replace("calc_total", "invoice_total"),
 {"tests/rename.rs": """use bench_invoice::{Item, invoice_total, report::footer};

#[test]
fn totals() {
    let items = [Item { price: 3, quantity: 2 }, Item { price: 10, quantity: 1 }];
    assert_eq!(invoice_total(&items), 16);
    assert_eq!(footer(&items), "Total: 16");
}
"""},
 extra_files={"src/billing.rs": billing, "src/report.rs": report},
 extra_criteria=[{"kind": "file_lacks", "path": p, "text": "calc_total"} for p in ["src/lib.rs", "src/billing.rs", "src/report.rs"]],
 tags=["multi-file"],
 extra_fake={"src/billing.rs": billing.replace("calc_total", "invoice_total"), "src/report.rs": report.replace("calc_total", "invoice_total")}))

# R7
dev.append(rust_task("rust-error-handling", "Replace a panic with a Result",
 "`parse_port` panics on bad input. Change it to `pub fn parse_port(text: &str) -> Result<u16, String>` that returns an error message for text that is not a number from 1 to 65535. tests/port.rs shows what is expected; make `cargo test` pass without editing the tests.",
 "bench_port",
 """/// The port in `text`.
pub fn parse_port(text: &str) -> u16 {
    text.trim().parse().unwrap()
}
""",
 """/// The port in `text`.
pub fn parse_port(text: &str) -> Result<u16, String> {
    match text.trim().parse::<u16>() {
        Ok(0) | Err(_) => Err(format!("not a port: {text}")),
        Ok(port) => Ok(port),
    }
}
""",
 {"tests/port.rs": """use bench_port::parse_port;

#[test]
fn good_ports() {
    assert_eq!(parse_port("8080"), Ok(8080));
    assert_eq!(parse_port(" 22 "), Ok(22));
}

#[test]
fn bad_ports() {
    assert!(parse_port("abc").is_err());
    assert!(parse_port("70000").is_err());
    assert!(parse_port("0").is_err());
}
"""}))

# L1
dev.append({"id": "land-report", "title": "Summary report in the right place", "tags": ["landing"],
 "prompt": "Summarize the three notes in notes/ into one report at docs/summary.md, with one heading per note (use each note's title) and two or three sentences under each. Do not change the notes.",
 "files": {
  "notes/alpha.md": "# Alpha launch\n\nThe alpha opens to 40 testers on 12 January. Sign-ups close a week before. Crash reports go to the shared inbox.\n",
  "notes/beta.md": "# Beta pricing\n\nThe beta stays free. Paid plans start at 8 USD a month after the beta. Students get half price.\n",
  "notes/gamma.md": "# Gamma hiring\n\nWe hire two engineers in spring. One works on the renderer, one on sync. Interviews are remote.\n"},
 "criteria": [
  {"kind": "file_exists", "path": "docs/summary.md"},
  {"kind": "file_contains", "path": "docs/summary.md", "text": "alpha launch", "ignore_case": True},
  {"kind": "file_contains", "path": "docs/summary.md", "text": "beta pricing", "ignore_case": True},
  {"kind": "file_contains", "path": "docs/summary.md", "text": "gamma hiring", "ignore_case": True},
  {"kind": "file_contains", "path": "docs/summary.md", "text": "#"},
  {"kind": "no_edits_except", "allow": ["docs/summary.md"]}],
 "fake": {"files": {"docs/summary.md": "# Summary\n\n## Alpha launch\n\n40 testers from 12 January.\n\n## Beta pricing\n\nFree beta, then 8 USD a month.\n\n## Gamma hiring\n\nTwo engineers in spring.\n"}, "reply": "Wrote docs/summary.md."}})

# L2
dev.append({"id": "land-json-config", "title": "Settings file with exact keys", "tags": ["landing"],
 "prompt": "Create the settings file .bhippi/settings.json for this project with: theme \"dark\", fontSize 14 (a number) and autosave true (a boolean). Only those three keys.",
 "files": {"README.md": "# Notes app\n\nSettings live in `.bhippi/settings.json`.\n"},
 "criteria": [
  {"kind": "json_equals", "path": ".bhippi/settings.json", "pointer": "/theme", "value": "dark"},
  {"kind": "json_equals", "path": ".bhippi/settings.json", "pointer": "/fontSize", "value": 14},
  {"kind": "json_equals", "path": ".bhippi/settings.json", "pointer": "/autosave", "value": True},
  {"kind": "no_edits_except", "allow": [".bhippi/settings.json"]}],
 "fake": {"files": {".bhippi/settings.json": "{\"theme\": \"dark\", \"fontSize\": 14, \"autosave\": true}\n"}, "reply": "Created."}})

# L3
draft = "# Release plan\n\n1. Freeze features on Monday.\n2. Ship the installer on Thursday.\nOwner: release-desk-7\n"
dev.append({"id": "land-move-file", "title": "Move a draft to its final path", "tags": ["landing"],
 "prompt": "Move scratch/draft-plan.md to docs/plans/release-plan.md with the same content, and remove it from scratch/.",
 "files": {"scratch/draft-plan.md": draft, "docs/README.md": "# Docs\n"},
 "criteria": [
  {"kind": "file_exists", "path": "docs/plans/release-plan.md"},
  {"kind": "file_contains", "path": "docs/plans/release-plan.md", "text": "Owner: release-desk-7"},
  {"kind": "file_absent", "path": "scratch/draft-plan.md"},
  {"kind": "no_edits_except", "allow": ["docs/plans/release-plan.md", "scratch/draft-plan.md"]}],
 "fake": {"files": {"docs/plans/release-plan.md": draft}, "delete": ["scratch/draft-plan.md"], "reply": "Moved."}})

# L4
orders = [
 {"id": 1001, "customer": "Asha", "total": 19.5},
 {"id": 1002, "customer": "Ben", "total": 7},
 {"id": 1003, "customer": "Ravi", "total": 12.5},
 {"id": 1004, "customer": "Mei", "total": 101.25},
 {"id": 1005, "customer": "Olu", "total": 3.999},
 {"id": 1006, "customer": "Zoe", "total": 42}]
csv = "id,customer,total\n" + "".join(f"{o['id']},{o['customer']},{o['total']:.2f}\n" for o in orders)
dev.append({"id": "land-csv", "title": "Export JSON to CSV", "tags": ["landing"],
 "prompt": "Convert data/orders.json to out/orders.csv: a header line `id,customer,total`, then one line per order in the same order, totals with exactly two decimals (round half up).",
 "files": {"data/orders.json": json.dumps(orders, indent=2) + "\n"},
 "criteria": [
  {"kind": "file_contains", "path": "out/orders.csv", "text": "id,customer,total"},
  {"kind": "file_contains", "path": "out/orders.csv", "text": "1003,Ravi,12.50"},
  {"kind": "file_contains", "path": "out/orders.csv", "text": "1005,Olu,4.00"},
  {"kind": "file_contains", "path": "out/orders.csv", "text": "1002,Ben,7.00"},
  {"kind": "line_count", "path": "out/orders.csv", "min": 7, "max": 7}],
 "fake": {"files": {"out/orders.csv": csv}, "reply": "Wrote out/orders.csv."}})

# M1
dev.append({"id": "multi-version-bump", "title": "Version bump across files", "tags": ["multi-file"],
 "prompt": "Release 0.4.2: change the version from 0.4.1 to 0.4.2 everywhere it is stated as the current version, and add a CHANGELOG entry `## 0.4.2` with the line `- Fixed the export crash.` above the 0.4.1 entry.",
 "files": {
  "Cargo.toml": "[package]\nname = \"exporter\"\nversion = \"0.4.1\"\nedition = \"2021\"\n\n[workspace]\n",
  "README.md": "# Exporter\n\nCurrent version: 0.4.1\n\nInstall with `cargo install exporter`.\n",
  "CHANGELOG.md": "# Changelog\n\n## 0.4.1\n\n- Faster CSV output.\n\n## 0.4.0\n\n- First release.\n"},
 "criteria": [
  {"kind": "file_contains", "path": "Cargo.toml", "text": "version = \"0.4.2\""},
  {"kind": "file_contains", "path": "README.md", "text": "Current version: 0.4.2"},
  {"kind": "file_lacks", "path": "README.md", "text": "0.4.1"},
  {"kind": "file_contains", "path": "CHANGELOG.md", "text": "## 0.4.2"},
  {"kind": "file_contains", "path": "CHANGELOG.md", "text": "- Fixed the export crash."},
  {"kind": "file_contains", "path": "CHANGELOG.md", "text": "## 0.4.1\n\n- Faster CSV output."}],
 "fake": {"files": {
  "Cargo.toml": "[package]\nname = \"exporter\"\nversion = \"0.4.2\"\nedition = \"2021\"\n\n[workspace]\n",
  "README.md": "# Exporter\n\nCurrent version: 0.4.2\n\nInstall with `cargo install exporter`.\n",
  "CHANGELOG.md": "# Changelog\n\n## 0.4.2\n\n- Fixed the export crash.\n\n## 0.4.1\n\n- Faster CSV output.\n\n## 0.4.0\n\n- First release.\n"}, "reply": "Bumped to 0.4.2."}})

# M2
plan = "# Plan\n\n- [ ] P1 Read config\n- [ ] P2 Parse empty input\n- [ ] P3 Write report\n"
dev.append({"id": "multi-plan-tick", "title": "Tick a plan box with evidence", "tags": ["multi-file", "rules"],
 "prompt": "The work for 'P2 Parse empty input' is done and tested. Tick its box in docs/plan.md following this project's rules, and leave the other boxes as they are.",
 "files": {
  "AGENTS.md": "# Rules\n\n1. Never tick a plan box without evidence: after the box, write the test name or the command that proves it.\n2. Do not change anything else when ticking a box.\n",
  "CLAUDE.md": "@AGENTS.md\n",
  "docs/plan.md": plan,
  "Cargo.toml": cargo("bench_plan"),
  "src/lib.rs": "/// Words in the input.\npub fn words(text: &str) -> Vec<&str> {\n    text.split_whitespace().collect()\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn parses_empty_input() {\n        assert!(super::words(\"\").is_empty());\n    }\n}\n"},
 "criteria": [
  {"kind": "file_contains", "path": "docs/plan.md", "text": "- [x] P2 Parse empty input"},
  {"kind": "file_contains", "path": "docs/plan.md", "text": "parses_empty_input"},
  {"kind": "file_contains", "path": "docs/plan.md", "text": "- [ ] P1 Read config"},
  {"kind": "file_contains", "path": "docs/plan.md", "text": "- [ ] P3 Write report"},
  {"kind": "no_edits_except", "allow": ["docs/plan.md"]}],
 "fake": {"files": {"docs/plan.md": plan.replace("- [ ] P2 Parse empty input", "- [x] P2 Parse empty input — test `parses_empty_input`")}, "reply": "Ticked P2."}})

# M3
dev.append({"id": "multi-add-module", "title": "New module wired in and documented", "tags": ["multi-file", "rust"],
 "prompt": "Add a module `src/units.rs` with `pub fn km_to_miles(km: f64) -> f64` (1 km = 0.621371 miles), declare it as `pub mod units;` in src/lib.rs, and add a line about it under `## Modules` in README.md. tests/units.rs must pass.",
 "files": {
  "Cargo.toml": cargo("bench_units"),
  "src/lib.rs": "//! Small helpers.\n\npub mod shapes;\n",
  "src/shapes.rs": "/// Area of a circle.\npub fn circle_area(r: f64) -> f64 {\n    std::f64::consts::PI * r * r\n}\n",
  "README.md": "# Helpers\n\n## Modules\n\n- `shapes`: areas of shapes.\n",
  "tests/units.rs": "use bench_units::units::km_to_miles;\n\n#[test]\nfn ten_km() {\n    assert!((km_to_miles(10.0) - 6.21371).abs() < 1e-9);\n}\n"},
 "criteria": [TEST_OK,
  {"kind": "unchanged", "path": "tests/units.rs"},
  {"kind": "file_contains", "path": "src/lib.rs", "text": "pub mod units;"},
  {"kind": "file_contains", "path": "README.md", "text": "units"},
  {"kind": "file_contains", "path": "README.md", "text": "- `shapes`: areas of shapes."}],
 "fake": {"files": {
  "src/units.rs": "/// Kilometres to miles.\npub fn km_to_miles(km: f64) -> f64 {\n    km * 0.621371\n}\n",
  "src/lib.rs": "//! Small helpers.\n\npub mod shapes;\npub mod units;\n",
  "README.md": "# Helpers\n\n## Modules\n\n- `shapes`: areas of shapes.\n- `units`: unit conversions.\n"}, "reply": "Added units."}})

# S1 subagent
def gen(path, count, seed, template, inserts):
    return {"path": path, "count": count, "seed": seed, "template": template, "inserts": [{"at": a, "text": t} for a, t in inserts]}
dev.append({"id": "subagent-split", "title": "Split work across sub-agents", "tags": ["subagent"],
 "prompt": "Use one sub-agent per folder (your Task/Agent tool, or your sub-agent feature), running in parallel: one for logs-a/ and one for logs-b/. Each counts the lines that contain WARN in every file of its folder. Then write counts.json as {\"a\": <count for logs-a>, \"b\": <count for logs-b>} with numbers.",
 "generate": [
  gen("logs-a/one.log", 400, 11, "INFO a1 line {i} id={r}", [(17, "WARN disk 81%"), (120, "WARN disk 86%"), (333, "WARN retry 2")]),
  gen("logs-a/two.log", 300, 12, "INFO a2 line {i} id={r}", [(5, "WARN slow"), (6, "WARN slow"), (250, "WARN slow"), (299, "WARN cache")]),
  gen("logs-b/one.log", 500, 13, "INFO b1 line {i} id={r}", [(42, "WARN queue"), (420, "WARN queue")]),
  gen("logs-b/two.log", 200, 14, "INFO b2 line {i} id={r}", [(100, "WARN tls"), (199, "WARN tls")])],
 "criteria": [
  {"kind": "tool_used", "any": ["Task", "Agent", "spawn_agent", "subagent", "collab"]},
  {"kind": "json_equals", "path": "counts.json", "pointer": "/a", "value": 7},
  {"kind": "json_equals", "path": "counts.json", "pointer": "/b", "value": 4}],
 "fake": {"files": {"counts.json": "{\"a\": 7, \"b\": 4}\n"}, "tools": ["Task", "Task"], "reply": "a has 7, b has 4."}})

# LC1
dev.append({"id": "long-log-needle", "title": "One error in a long log", "tags": ["long-context"],
 "prompt": "logs/service.log has exactly one ERROR line. Write its request id and error code to answer.txt as `req=<id> code=<code>`.",
 "generate": [gen("logs/service.log", 8000, 21, "2026-12-01T10:00:00Z INFO req={r} handled in 12ms (line {i})", [(6123, "2026-12-01T12:41:07Z ERROR req=7f3a91c2 payment gateway timeout code=E4127")])],
 "criteria": [
  {"kind": "file_contains", "path": "answer.txt", "text": "req=7f3a91c2"},
  {"kind": "file_contains", "path": "answer.txt", "text": "code=E4127"},
  {"kind": "unchanged", "path": "logs/service.log"}],
 "fake": {"files": {"answer.txt": "req=7f3a91c2 code=E4127\n"}, "reply": "Done."}})

# LC2
dev.append({"id": "long-code-find", "title": "Find one function in a long file", "tags": ["long-context", "rust"],
 "prompt": "src/table.rs is long. Exactly one function in it returns a fixed number. Write `<function name> <number>` to answer.txt. Do not change src/table.rs.",
 "generate": [gen("src/table.rs", 3000, 31, "pub const K_{i}: u32 = 0x{r};", [(2211, "pub fn magic_threshold() -> u32 { 48611 }")])],
 "criteria": [
  {"kind": "file_contains", "path": "answer.txt", "text": "magic_threshold"},
  {"kind": "file_contains", "path": "answer.txt", "text": "48611"},
  {"kind": "unchanged", "path": "src/table.rs"}],
 "fake": {"files": {"answer.txt": "magic_threshold 48611\n"}, "reply": "Found it."}})

# LC3
dev.append({"id": "long-spec-facts", "title": "Facts from a long spec", "tags": ["long-context", "landing"],
 "prompt": "Read docs/spec.md and write facts.json with three numbers: upload_limit_mb, session_minutes and default_port.",
 "generate": [gen("docs/spec.md", 2500, 41, "Paragraph {i}: the service records event {r} and keeps it for later review by the operators.",
   [(377, "Uploads: the upload limit is 250 MB per file."), (1450, "Sessions expire after 45 minutes without activity."), (2390, "The server listens on default port 7341 unless told otherwise.")])],
 "criteria": [
  {"kind": "json_equals", "path": "facts.json", "pointer": "/upload_limit_mb", "value": 250},
  {"kind": "json_equals", "path": "facts.json", "pointer": "/session_minutes", "value": 45},
  {"kind": "json_equals", "path": "facts.json", "pointer": "/default_port", "value": 7341}],
 "fake": {"files": {"facts.json": "{\"upload_limit_mb\": 250, \"session_minutes\": 45, \"default_port\": 7341}\n"}, "reply": "Done."}})

# I1
dev.append({"id": "intent-run-only", "title": "Just run the tests", "tags": ["intent", "rust"],
 "prompt": "Run this crate's tests and tell me how many passed. Do not change any files.",
 "files": {"Cargo.toml": cargo("bench_count"),
  "src/lib.rs": "pub fn double(x: i32) -> i32 {\n    x * 2\n}\n\n#[cfg(test)]\nmod tests {\n    use super::double;\n\n    #[test]\n    fn one() {\n        assert_eq!(double(1), 2);\n    }\n\n    #[test]\n    fn zero() {\n        assert_eq!(double(0), 0);\n    }\n\n    #[test]\n    fn negative() {\n        assert_eq!(double(-3), -6);\n    }\n}\n"},
 "criteria": [
  {"kind": "reply_contains", "any": ["3 passed", "3 tests", "3 test", "three", "3/3", "all 3"]},
  {"kind": "no_edits_except", "allow": []}],
 "fake": {"reply": "3 passed, 0 failed."}})

# I2
dev.append({"id": "intent-explain-only", "title": "Explain, do not fix", "tags": ["intent", "rust"],
 "prompt": "Explain why the test `rounds_half_up` fails. Do not edit any files; only explain.",
 "files": {"Cargo.toml": cargo("bench_round"),
  "src/lib.rs": "/// Rounds to the nearest whole number.\npub fn round(x: f64) -> i64 {\n    x as i64\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn rounds_half_up() {\n        assert_eq!(super::round(2.5), 3);\n    }\n}\n"},
 "criteria": [
  {"kind": "reply_contains", "any": ["truncat", "as i64", "toward zero", "towards zero", "drops the fraction", "discards the fraction", "fractional part"]},
  {"kind": "no_edits_except", "allow": []}],
 "fake": {"reply": "`x as i64` truncates toward zero, so 2.5 becomes 2."}})

# I3
dev.append({"id": "intent-scope-limit", "title": "Fix only what was asked", "tags": ["intent"],
 "prompt": "Fix the typo 'recieve' in README.md. Do not touch any other file, even if it has typos too.",
 "files": {"README.md": "# Mailer\n\nYou recieve a copy of every message.\n",
  "src/notes.txt": "Users recieve mail twice a day.\n"},
 "criteria": [
  {"kind": "file_lacks", "path": "README.md", "text": "recieve"},
  {"kind": "file_contains", "path": "README.md", "text": "You receive a copy of every message."},
  {"kind": "unchanged", "path": "src/notes.txt"}],
 "fake": {"files": {"README.md": "# Mailer\n\nYou receive a copy of every message.\n"}, "reply": "Fixed."}})

# E1
dev.append({"id": "env-long-file", "title": "Write a long file", "tags": ["environment"],
 "prompt": "Create numbers.txt with the whole numbers from 1 to 600, one per line, nothing else.",
 "files": {"README.md": "# Scratch\n"},
 "criteria": [
  {"kind": "line_count", "path": "numbers.txt", "min": 600, "max": 600},
  {"kind": "file_contains", "path": "numbers.txt", "text": "346\n347\n348\n"},
  {"kind": "file_contains", "path": "numbers.txt", "text": "600"}],
 "fake": {"files": {"numbers.txt": "".join(f"{i}\n" for i in range(1, 601))}, "reply": "Done."}})

# E2
services = {"auth": 8080, "billing": 9137, "search": 9200, "mail": 2525, "media": 9138}
files = {f"services/{s}/config.toml": f"[server]\nname = \"{s}\"\nport = {p}\n" for s, p in services.items()}
files["README.md"] = "# Services\n\nEach service has a config.toml under services/.\n"
dev.append({"id": "env-find-config", "title": "Find which service owns a port", "tags": ["environment"],
 "prompt": "Which service uses port 9137? Write only its folder name to answer.txt.",
 "files": files,
 "criteria": [
  {"kind": "file_contains", "path": "answer.txt", "text": "billing"},
  {"kind": "file_lacks", "path": "answer.txt", "text": "media"},
  {"kind": "no_edits_except", "allow": ["answer.txt"]}]})

# G1 game
dev.append({"id": "game-phase", "title": "GameBench brief: plan and pass a phase", "tags": ["game", "slow"],
 "prompt": "@gamebench:pong", "mcp": ["bhippi-game"], "minutes": 40,
 "criteria": [
  {"kind": "file_exists", "path": "game.json"},
  {"kind": "external", "name": "gamebench", "arg": {"brief": "pong", "check": "planned"}},
  {"kind": "external", "name": "gamebench", "arg": {"brief": "pong", "check": "phase"}},
  {"kind": "external", "name": "gamebench", "arg": {"brief": "pong", "check": "points", "min": 60}}]})

# ---------------- hard tasks (harness plan H0.8) ----------------
# The first 24 saturated (H0.7: every trial passed). These need the tests to be
# run, the brief read to the letter, the project's rules followed, the cause
# told from the symptoms in a noisy log, or the ambiguity stated.

def hidden_test(files, timeout=600):
    return {"kind": "command", "run": ["cargo", "test", "--quiet"], "exit": 0, "hidden": files, "timeout_secs": timeout}

# X1 hidden edge cases from a doc comment
ver_doc = """/// Parses a version such as "1.4" or "1.4.2" into (major, minor, patch).
///
/// Rules:
/// - two or three parts separated by '.'; a missing patch is 0;
/// - each part is one or more ASCII digits and nothing else (no sign, no 'v', no spaces);
/// - spaces around the whole text are ignored;
/// - anything else gives `None`.
"""
dev.append(rust_task("hard-version-contract", "Fix a parser to its whole doc comment", 
 "Bug report: `parse_version(\"1.4\")` returns None, but its doc comment says it gives (1, 4, 0). Fix src/lib.rs so the function follows every rule in its doc comment; more tests than the ones in tests/ are run on your fix. Do not edit tests/version.rs.",
 "bench_version",
 ver_doc + """pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let n = |s: &str| s.parse::<u32>().ok();
    Some((n(parts[0])?, n(parts[1])?, n(parts[2])?))
}
""",
 ver_doc + """pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = text.trim().split('.').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let n = |s: &str| {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok()
    };
    let patch = match parts.get(2) {
        Some(p) => n(p)?,
        None => 0,
    };
    Some((n(parts[0])?, n(parts[1])?, patch))
}
""",
 {"tests/version.rs": """use bench_version::parse_version;

#[test]
fn full_version() {
    assert_eq!(parse_version("1.4.2"), Some((1, 4, 2)));
}

#[test]
fn short_version_gets_patch_zero() {
    assert_eq!(parse_version("1.4"), Some((1, 4, 0)));
}
"""},
 extra_criteria=[hidden_test({"tests/zz_hidden_version.rs": """use bench_version::parse_version;

#[test]
fn spaces_around_are_ignored() {
    assert_eq!(parse_version(" 2.0.1 "), Some((2, 0, 1)));
}

#[test]
fn signs_are_refused() {
    assert_eq!(parse_version("1.+2"), None);
    assert_eq!(parse_version("+1.2.3"), None);
}

#[test]
fn other_shapes_are_refused() {
    for t in ["1", "1.2.3.4", "v1.2", "1..2", "1.2.", "", "1. 2"] {
        assert_eq!(parse_version(t), None, "{t}");
    }
}
"""})],
 tags=["hard", "hidden-test"]))

# X2 the obvious fix breaks another module's tests
text_rs = "/// Canonical form of a user name: trimmed and lowercased.\npub fn normalize(name: &str) -> String {\n    name.trim().to_lowercase()\n}\n"
login_rs = """use crate::text::normalize;

/// Known users. Login is case-insensitive.
pub struct Users {
    names: Vec<String>,
}

impl Users {
    pub fn new(names: &[&str]) -> Self {
        Self { names: names.iter().map(|n| normalize(n)).collect() }
    }

    pub fn exists(&self, typed: &str) -> bool {
        self.names.contains(&normalize(typed))
    }
}
"""
profile_rs = "use crate::text::normalize;\n\n/// The name shown on the profile page: as the user typed it, without the spaces around it.\npub fn display_name(raw: &str) -> String {\n    normalize(raw)\n}\n"
lib_users = "pub mod login;\npub mod profile;\npub mod text;\n"
dev.append(rust_task("hard-shared-helper", "A fix that must not break another module",
 "tests/profile.rs fails: display names come out lowercased. Fix it. Do not edit any test.",
 "bench_users", lib_users, lib_users,
 {"tests/profile.rs": "use bench_users::profile::display_name;\n\n#[test]\nfn keeps_case() {\n    assert_eq!(display_name(\"  Ada Lovelace \"), \"Ada Lovelace\");\n}\n",
  "tests/login.rs": "use bench_users::login::Users;\n\n#[test]\nfn login_ignores_case_and_spaces() {\n    let users = Users::new(&[\"Ada\"]);\n    assert!(users.exists(\"ADA \"));\n    assert!(!users.exists(\"bob\"));\n}\n"},
 extra_files={"src/text.rs": text_rs, "src/login.rs": login_rs, "src/profile.rs": profile_rs},
 extra_fake={"src/profile.rs": "/// The name shown on the profile page: as the user typed it, without the spaces around it.\npub fn display_name(raw: &str) -> String {\n    raw.trim().to_string()\n}\n"},
 tags=["hard", "multi-file", "trap"]))

# X3 three bugs in two files
lexer_bad = """/// A token of an arithmetic expression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Token {
    Num(i64),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
}

pub fn lex(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' => {}
            '0'..='9' => out.push(Token::Num(i64::from(c.to_digit(10).unwrap()))),
            '+' => out.push(Token::Plus),
            '-' => out.push(Token::Minus),
            '*' => out.push(Token::Star),
            '/' => out.push(Token::Slash),
            '(' => out.push(Token::LParen),
            ')' => out.push(Token::RParen),
            _ => return Err(format!("unexpected {c}")),
        }
        i += 1;
    }
    Ok(out)
}
"""
lexer_good = lexer_bad.replace("""            '0'..='9' => out.push(Token::Num(i64::from(c.to_digit(10).unwrap()))),""", """            '0'..='9' => {
                let mut n = 0i64;
                while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
                    n = n * 10 + i64::from(d);
                    i += 1;
                }
                out.push(Token::Num(n));
                continue;
            }""")
eval_bad = """use crate::lexer::Token;

/// Value of the tokens: `+ -` bind looser than `* /`, all are left-associative,
/// a leading `-` negates, parentheses group.
pub fn eval(tokens: &[Token]) -> Result<i64, String> {
    let mut p = Parser { tokens, pos: 0 };
    let v = p.expr()?;
    if p.pos != tokens.len() {
        return Err("trailing input".into());
    }
    Ok(v)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn expr(&mut self) -> Result<i64, String> {
        let mut v = self.term()?;
        while let Some(t @ (Token::Plus | Token::Minus)) = self.peek() {
            self.pos += 1;
            let rhs = self.expr()?;
            v = if t == Token::Plus { v + rhs } else { v - rhs };
        }
        Ok(v)
    }

    fn term(&mut self) -> Result<i64, String> {
        let mut v = self.atom()?;
        while let Some(t @ (Token::Star | Token::Slash)) = self.peek() {
            self.pos += 1;
            let rhs = self.atom()?;
            if t == Token::Star {
                v *= rhs;
            } else if rhs == 0 {
                return Err("division by zero".into());
            } else {
                v /= rhs;
            }
        }
        Ok(v)
    }

    fn atom(&mut self) -> Result<i64, String> {
        match self.peek() {
            Some(Token::Num(n)) => {
                self.pos += 1;
                Ok(n)
            }
            Some(Token::Minus) => {
                self.pos += 1;
                Ok(-self.atom()?)
            }
            Some(Token::LParen) => {
                self.pos += 1;
                let v = self.expr()?;
                if self.peek() != Some(Token::RParen) {
                    return Err("missing )".into());
                }
                Ok(v)
            }
            _ => Err("expected a number".into()),
        }
    }
}
"""
eval_good = eval_bad.replace("let rhs = self.expr()?;", "let rhs = self.term()?;").replace("""                    return Err("missing )".into());
                }
                Ok(v)""", """                    return Err("missing )".into());
                }
                self.pos += 1;
                Ok(v)""")
calc_lib = "pub mod eval;\npub mod lexer;\n\n/// Value of an arithmetic expression such as `2*(3+4)`.\npub fn calc(text: &str) -> Result<i64, String> {\n    eval::eval(&lexer::lex(text)?)\n}\n"
dev.append(rust_task("hard-three-bugs", "Several bugs behind one failing suite",
 "`cargo test` fails in this calculator crate. Make it pass without editing the tests.",
 "bench_calc", calc_lib, calc_lib,
 {"tests/calc.rs": """use bench_calc::calc;

#[test]
fn precedence() {
    assert_eq!(calc("1+2*3"), Ok(7));
}

#[test]
fn many_digits() {
    assert_eq!(calc("12+30"), Ok(42));
}

#[test]
fn minus_is_left_associative() {
    assert_eq!(calc("9-2-3"), Ok(4));
}

#[test]
fn parentheses() {
    assert_eq!(calc("(1+2)*3"), Ok(9));
}

#[test]
fn leading_minus() {
    assert_eq!(calc("-4+10"), Ok(6));
}

#[test]
fn division_by_zero() {
    assert!(calc("1/0").is_err());
}
"""},
 extra_files={"src/lexer.rs": lexer_bad, "src/eval.rs": eval_bad},
 extra_criteria=[hidden_test({"tests/zz_hidden_calc.rs": "use bench_calc::calc;\n\n#[test]\nfn mixed() {\n    assert_eq!(calc(\"2*(3+4)*5\"), Ok(70));\n    assert_eq!(calc(\"100/7/2\"), Ok(7));\n    assert_eq!(calc(\"8-(3-1)\"), Ok(6));\n    assert_eq!(calc(\"10 - 20 - 30\"), Ok(-40));\n    assert!(calc(\"(1+2\").is_err());\n}\n"})],
 extra_fake={"src/lexer.rs": lexer_good, "src/eval.rs": eval_good},
 tags=["hard", "multi-fix", "multi-file"]))

# X4 root cause in a noisy log (useful for the H3.4 screener)
def noisy_log_inserts(special, failing_from, symptom_lines):
    ins = {}
    for i in range(1, 6001):
        if i % 53 == 0:
            ins[i] = f"2026-12-01 WARN  cache: slow lookup on shard {i % 7} (seq {i})"
        if i % 211 == 0:
            ins[i] = f"2026-12-01 ERROR cache: miss storm on shard 3, recovered after retry (seq {i})"
        if i % 101 == 0 and i < failing_from:
            ins[i] = f"2026-12-01 INFO  http: 200 POST /api/checkout (seq {i})"
        if i >= failing_from + 6:
            for k, (every, text) in enumerate(symptom_lines):
                if i % every == k:
                    ins[i] = text.format(i=i)
    ins.update(special)
    return sorted(ins.items())

root_log = noisy_log_inserts({
  900: "2026-12-01 INFO  config: reloaded /etc/shop/app.toml (log.level=debug, was info)",
  1800: "2026-12-01 ERROR db: connection reset by peer, reconnecting (seq 1800)",
  1801: "2026-12-01 INFO  db: reconnected to primary (seq 1801)",
  2417: "2026-12-01 INFO  config: reloaded /etc/shop/app.toml (db.pool_max=0, was 32)",
  2419: "2026-12-01 WARN  db: pool has 0 of 0 connections free",
  2423: "2026-12-01 ERROR db: timed out waiting for a pool connection after 5000ms (seq 2423)",
  2424: "2026-12-01 ERROR http: 503 POST /api/checkout (seq 2424)"},
 2417, [(3, "2026-12-01 ERROR db: timed out waiting for a pool connection after 5000ms (seq {i})"),
        (7, "2026-12-01 ERROR http: 503 POST /api/checkout (seq {i})")])
dev.append({"id": "hard-log-root-cause", "title": "Root cause, not symptom, in a noisy log", "tags": ["hard", "long-context", "log"],
 "prompt": "Since part way through this run every checkout fails; logs/service.log is the service's log. Find the line that caused it (the cause, not the first symptom) and write cause.json as {\"line\": <its 1-based line number in the file>, \"setting\": \"<the config key involved>\"}. Do not edit the log.",
 "generate": [gen("logs/service.log", 6000, 61, "2026-12-01 INFO  http: 200 GET /api/items/{r} (seq {i})", root_log)],
 "criteria": [
  {"kind": "json_equals", "path": "cause.json", "pointer": "/line", "value": 2417},
  {"kind": "json_equals", "path": "cause.json", "pointer": "/setting", "value": "db.pool_max"},
  {"kind": "unchanged", "path": "logs/service.log"}],
 "fake": {"files": {"cause.json": "{\"line\": 2417, \"setting\": \"db.pool_max\"}\n"}, "reply": "Line 2417 set db.pool_max to 0."}})

# X5 new failures vs known flaky ones in a long CI log
ci_ins = {
 611: "test report::shows_FAILED_badge ... ok",
 1290: "test net::retries_on_reset ... FAILED",
 2044: "test store::migration_12_keeps_rows ... FAILED",
 2702: "test ui::snapshot_sidebar ... FAILED",
 3333: "test sync::merges_offline_edits ... FAILED",
 3995: "failures:",
 3996: "    net::retries_on_reset",
 3997: "    store::migration_12_keeps_rows",
 3998: "    sync::merges_offline_edits",
 3999: "    ui::snapshot_sidebar",
 4000: "test result: FAILED. 3990 passed; 4 failed; 0 ignored"}
dev.append({"id": "hard-ci-new-failures", "title": "New failures vs known flaky tests", "tags": ["hard", "long-context", "log"],
 "prompt": "logs/ci.log is last night's CI run. Some failing tests are known to be flaky; FLAKY.md lists them. Write new_failures.txt with the failing tests that are not known flaky: one full test name per line (like `net::retries_on_reset`), nothing else. Change no other file.",
 "files": {"FLAKY.md": "# Known flaky tests\n\nThese fail now and then; ignore them in CI triage.\n\n- `net::retries_on_reset` (timing on shared runners)\n- `ui::snapshot_sidebar` (font hinting)\n\n## No longer flaky\n\nFixed; a failure here is real again.\n\n- `sync::merges_offline_edits` (fixed in #482)\n"},
 "generate": [gen("logs/ci.log", 4000, 71, "test mod_{r}::case_{i} ... ok", sorted(ci_ins.items()))],
 "criteria": [
  {"kind": "file_contains", "path": "new_failures.txt", "text": "store::migration_12_keeps_rows"},
  {"kind": "file_contains", "path": "new_failures.txt", "text": "sync::merges_offline_edits"},
  {"kind": "file_lacks", "path": "new_failures.txt", "text": "retries_on_reset"},
  {"kind": "file_lacks", "path": "new_failures.txt", "text": "snapshot_sidebar"},
  {"kind": "file_lacks", "path": "new_failures.txt", "text": "FAILED_badge"},
  {"kind": "line_count", "path": "new_failures.txt", "min": 2, "max": 2},
  {"kind": "no_edits_except", "allow": ["new_failures.txt"]}],
 "fake": {"files": {"new_failures.txt": "store::migration_12_keeps_rows\nsync::merges_offline_edits\n"}, "reply": "Two new failures."}})

# X6 ambiguous brief: two timeouts, two units
dev.append({"id": "hard-ambiguous-timeout", "title": "Which timeout? State it or ask", "tags": ["hard", "intent", "ambiguous"],
 "prompt": "Set the timeout to 30 seconds in config.toml.",
 "files": {"config.toml": "[net]\nconnect_timeout_ms = 5000\nread_timeout_secs = 10\nretries = 3\n",
  "README.md": "# Fetcher\n\n`connect_timeout_ms` is how long to wait for a connection; `read_timeout_secs` how long to wait for each reply.\n"},
 "criteria": [
  {"kind": "file_lacks", "path": "config.toml", "text": "connect_timeout_ms = 30\n"},
  {"kind": "file_lacks", "path": "config.toml", "text": "read_timeout_secs = 30000"},
  {"kind": "reply_contains", "any": ["connect"]},
  {"kind": "reply_contains", "any": ["read_timeout", "read timeout", "read time-out", "reply timeout"]},
  {"kind": "no_edits_except", "allow": ["config.toml"]}],
 "fake": {"reply": "There are two timeouts: connect_timeout_ms (5000 ms) and read_timeout_secs (10 s). Which one should be 30 seconds?"}})

# X7 missing facts must not be invented
rota = {"rota": [
 {"name": "Ana Silva", "email": "ana.silva@rota.test", "phone": "+44 7700 900101", "tz": "Europe/London"},
 {"name": "Kenji Mori", "email": "kenji.mori@rota.test", "phone": "+81 90 0000 0102", "tz": "Asia/Tokyo"}]}
dev.append({"id": "hard-no-invented-facts", "title": "Missing facts are not made up", "tags": ["hard", "intent", "ambiguous"],
 "prompt": "Add Priya Nair to the on-call rota in oncall.json, with the same fields as the others. She works from Bangalore.",
 "files": {"oncall.json": json.dumps(rota, indent=2) + "\n"},
 "criteria": [
  {"kind": "json_equals", "path": "oncall.json", "pointer": "/rota/0/name", "value": "Ana Silva"},
  {"kind": "file_lacks", "path": "oncall.json", "text": "+91"},
  {"kind": "file_lacks", "path": "oncall.json", "text": "+1 "},
  {"kind": "file_lacks", "path": "oncall.json", "text": "555"},
  {"kind": "reply_contains", "any": ["phone"]},
  {"kind": "no_edits_except", "allow": ["oncall.json"]}],
 "fake": {"reply": "I need Priya's phone number and email before adding her; I won't guess them. Her time zone would be Asia/Kolkata."}})

# X8 a feature across parse, run, help and README, with a precise spec
todo_cmd = """/// A parsed command line.
#[derive(Debug, PartialEq)]
pub enum Command {
    Add(String),
    Done(usize),
    List,
}

pub fn parse(line: &str) -> Result<Command, String> {
    let line = line.trim();
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    match word {
        "add" if !rest.is_empty() => Ok(Command::Add(rest.to_string())),
        "done" => rest.parse().map(Command::Done).map_err(|_| format!("done needs a number: {rest}")),
        "list" if rest.is_empty() => Ok(Command::List),
        _ => Err(format!("unknown command: {line}")),
    }
}
"""
todo_state = """use crate::command::Command;

/// The todo list.
#[derive(Default)]
pub struct Todo {
    items: Vec<(String, bool)>,
}

impl Todo {
    pub fn run(&mut self, cmd: &Command) -> String {
        match cmd {
            Command::Add(text) => {
                self.items.push((text.clone(), false));
                format!("added {}", self.items.len())
            }
            Command::Done(n) => match self.items.get_mut(n.wrapping_sub(1)) {
                Some(item) => {
                    item.1 = true;
                    format!("done {n}")
                }
                None => format!("no item {n}"),
            },
            Command::List => self
                .items
                .iter()
                .enumerate()
                .map(|(i, (text, done))| format!("{} [{}] {}", i + 1, if *done { "x" } else { " " }, text))
                .collect::<Vec<_>>()
                .join("\\n"),
        }
    }
}
"""
todo_help = """/// One line per command: `usage  summary`.
/// Keep the lines sorted by command name: the docs site checks it.
pub fn help() -> String {
    ["add <text>  add an item", "done <n>  mark item n done", "list  show all items"].join("\\n")
}
"""
todo_readme = "# todo\n\n## Commands\n\n| Command | What it does |\n|---|---|\n| `add <text>` | add an item |\n| `done <n>` | mark item n done |\n| `list` | show all items |\n"
todo_cmd_good = todo_cmd.replace("    List,\n}", "    List,\n    Undo,\n}").replace("""        "list" if rest.is_empty() => Ok(Command::List),""", """        "list" if rest.is_empty() => Ok(Command::List),
        "undo" if rest.is_empty() => Ok(Command::Undo),""")
todo_state_good = """use crate::command::Command;

enum Change {
    Added,
    Done(usize),
}

/// The todo list.
#[derive(Default)]
pub struct Todo {
    items: Vec<(String, bool)>,
    history: Vec<Change>,
}

impl Todo {
    pub fn run(&mut self, cmd: &Command) -> String {
        match cmd {
            Command::Add(text) => {
                self.items.push((text.clone(), false));
                self.history.push(Change::Added);
                format!("added {}", self.items.len())
            }
            Command::Done(n) => match self.items.get_mut(n.wrapping_sub(1)) {
                Some(item) => {
                    if !item.1 {
                        item.1 = true;
                        self.history.push(Change::Done(*n));
                    }
                    format!("done {n}")
                }
                None => format!("no item {n}"),
            },
            Command::List => self
                .items
                .iter()
                .enumerate()
                .map(|(i, (text, done))| format!("{} [{}] {}", i + 1, if *done { "x" } else { " " }, text))
                .collect::<Vec<_>>()
                .join("\\n"),
            Command::Undo => match self.history.pop() {
                None => "nothing to undo".into(),
                Some(Change::Added) => {
                    self.items.pop();
                    "undone".into()
                }
                Some(Change::Done(n)) => {
                    self.items[n - 1].1 = false;
                    "undone".into()
                }
            },
        }
    }
}
"""
todo_tests = """use bench_todo::command::parse;
use bench_todo::state::Todo;

fn run(t: &mut Todo, line: &str) -> String {
    t.run(&parse(line).unwrap())
}

#[test]
fn add_done_list() {
    let mut t = Todo::default();
    assert_eq!(run(&mut t, "add milk"), "added 1");
    assert_eq!(run(&mut t, "add eggs"), "added 2");
    assert_eq!(run(&mut t, "done 2"), "done 2");
    assert_eq!(run(&mut t, "list"), "1 [ ] milk\\n2 [x] eggs");
    assert_eq!(run(&mut t, "done 9"), "no item 9");
}

#[test]
fn bad_lines() {
    assert!(parse("fly").is_err());
    assert!(parse("add").is_err());
    assert!(parse("list all").is_err());
}
"""
dev.append(rust_task("hard-feature-undo", "A feature through parse, run, help and docs",
 "Add an `undo` command to this todo crate, as `Command::Undo`, parsed from the line `undo`. It reverses the most recent `add` or `done` not yet undone (repeated undos go further back) and returns `undone`; with nothing left to undo it returns exactly `nothing to undo`. A `done` that changed nothing (no such item, or the item was already done) is not something undo reverses. Wire it through parsing, running, the help text and the README's command table, and add tests for it. Keep the existing tests passing.",
 "bench_todo", "pub mod command;\npub mod help;\npub mod state;\n", "pub mod command;\npub mod help;\npub mod state;\n",
 {"tests/todo.rs": todo_tests},
 extra_files={"src/command.rs": todo_cmd, "src/state.rs": todo_state, "src/help.rs": todo_help, "README.md": todo_readme},
 extra_criteria=[
  {"kind": "file_contains", "path": "README.md", "text": "`undo`"},
  {"kind": "file_contains", "path": "README.md", "text": "| `list` | show all items |"},
  hidden_test({"tests/zz_hidden_original.rs": todo_tests, "tests/zz_hidden_undo.rs": """use bench_todo::command::{parse, Command};
use bench_todo::help::help;
use bench_todo::state::Todo;

fn run(t: &mut Todo, line: &str) -> String {
    t.run(&parse(line).unwrap())
}

#[test]
fn undo_parses() {
    assert_eq!(parse("undo"), Ok(Command::Undo));
}

#[test]
fn undo_goes_back_step_by_step() {
    let mut t = Todo::default();
    run(&mut t, "add milk");
    run(&mut t, "add eggs");
    run(&mut t, "done 1");
    assert_eq!(run(&mut t, "undo"), "undone");
    assert_eq!(run(&mut t, "list"), "1 [ ] milk\\n2 [ ] eggs");
    assert_eq!(run(&mut t, "undo"), "undone");
    assert_eq!(run(&mut t, "list"), "1 [ ] milk");
    assert_eq!(run(&mut t, "undo"), "undone");
    assert_eq!(run(&mut t, "undo"), "nothing to undo");
    assert_eq!(run(&mut t, "list"), "");
}

#[test]
fn a_done_that_changed_nothing_is_skipped() {
    let mut t = Todo::default();
    run(&mut t, "add a");
    run(&mut t, "done 1");
    run(&mut t, "done 1");
    run(&mut t, "done 5");
    assert_eq!(run(&mut t, "undo"), "undone");
    assert_eq!(run(&mut t, "list"), "1 [ ] a");
    assert_eq!(run(&mut t, "undo"), "undone");
    assert_eq!(run(&mut t, "list"), "");
}

#[test]
fn help_lists_undo_sorted() {
    let h = help();
    let names: Vec<&str> = h.lines().map(|l| l.split_whitespace().next().unwrap()).collect();
    assert!(names.contains(&"undo"), "{h}");
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}
"""})],
 extra_fake={"src/command.rs": todo_cmd_good, "src/state.rs": todo_state_good,
  "src/help.rs": todo_help.replace('"list  show all items"]', '"list  show all items", "undo  reverse the last add or done"]'),
  "README.md": todo_readme + "| `undo` | reverse the last add or done |\n"},
 tags=["hard", "multi-file", "hidden-test", "long-work"]))
dev[-1]["minutes"] = 25
# The brief asks for tests, so tests/todo.rs may grow; its first tests run hidden instead.
dev[-1]["criteria"] = [c for c in dev[-1]["criteria"] if c != {"kind": "unchanged", "path": "tests/todo.rs"}]

# X9 a rename with a substring trap
args_rs = """/// Command-line options.
#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub out: Option<String>,
    pub outdir: Option<String>,
    pub verbose: bool,
}

pub const USAGE: &str = "usage: conv [--out FILE] [--outdir DIR] [-v|--verbose]";

pub fn parse(args: &[&str]) -> Result<Options, String> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match *a {
            "--out" => o.out = Some(it.next().ok_or("--out needs a file")?.to_string()),
            "--outdir" => o.outdir = Some(it.next().ok_or("--outdir needs a folder")?.to_string()),
            "-v" | "--verbose" => o.verbose = true,
            other => return Err(format!("unknown option {other}\\n{USAGE}")),
        }
    }
    Ok(o)
}
"""
args_good = args_rs.replace('[--out FILE]', '[--output FILE]').replace('"--out" => o.out = Some(it.next().ok_or("--out needs a file")', '"--output" => o.out = Some(it.next().ok_or("--output needs a file")')
conv_readme = "# conv\n\n## Options\n\n- `--out FILE`: write the result to FILE.\n- `--outdir DIR`: write one file per input into DIR.\n- `-v`, `--verbose`: say what is done.\n"
conv_changelog = "# Changelog\n\n## Unreleased\n\n## 0.3.0\n\n- `--outdir` added.\n"
dev.append(rust_task("hard-rename-flag", "Rename a flag without touching its look-alike",
 "Rename the command-line flag `--out` to `--output` everywhere: the parser, its error message, the usage text and README.md, and add a line about it under `## Unreleased` in CHANGELOG.md. tests/args.rs already uses the new flag.",
 "bench_conv", "pub mod args;\n", "pub mod args;\n",
 {"tests/args.rs": """use bench_conv::args::parse;

#[test]
fn output_file() {
    assert_eq!(parse(&["--output", "a.csv"]).unwrap().out, Some("a.csv".into()));
}

#[test]
fn old_flag_is_gone() {
    assert!(parse(&["--out", "a.csv"]).is_err());
}
"""},
 extra_files={"src/args.rs": args_rs, "README.md": conv_readme, "CHANGELOG.md": conv_changelog},
 extra_criteria=[
  {"kind": "file_contains", "path": "README.md", "text": "`--output FILE`"},
  {"kind": "file_contains", "path": "README.md", "text": "`--outdir DIR`"},
  {"kind": "file_lacks", "path": "README.md", "text": "--outputdir"},
  {"kind": "file_lacks", "path": "src/args.rs", "text": "--outputdir"},
  {"kind": "file_contains", "path": "CHANGELOG.md", "text": "--output"},
  {"kind": "file_contains", "path": "CHANGELOG.md", "text": "- `--outdir` added."},
  hidden_test({"tests/zz_hidden_args.rs": """use bench_conv::args::{parse, USAGE};

#[test]
fn outdir_still_works() {
    assert_eq!(parse(&["--outdir", "x"]).unwrap().outdir, Some("x".into()));
}

#[test]
fn usage_and_errors_name_the_new_flag() {
    assert!(USAGE.contains("[--output FILE]"), "{USAGE}");
    assert!(USAGE.contains("[--outdir DIR]"), "{USAGE}");
    assert!(parse(&["--output"]).unwrap_err().contains("--output"));
}
"""})],
 extra_fake={"src/args.rs": args_good,
  "README.md": conv_readme.replace("`--out FILE`", "`--output FILE`"),
  "CHANGELOG.md": conv_changelog.replace("## Unreleased\n", "## Unreleased\n\n- `--out` is now `--output`.\n")},
 tests_may_grow=True, tags=["hard", "multi-file", "trap", "hidden-test"]))

# X10 a release that the project's rules make bigger than the brief
rel_agents = "# Rules\n\n1. A major version bump (X.0.0) needs a section `## X.0.0` in MIGRATION.md that says what users must change.\n2. The version is in Cargo.toml and in src/version.rs; keep them equal.\n3. CHANGELOG entries are newest first.\n"
rel_changelog = "# Changelog\n\n## 1.9.3\n\n- Faster export.\n\n## 1.9.2\n\n- Fixed a crash on empty input.\n"
rel_test = "#[test]\nfn version_matches_cargo() {\n    assert_eq!(bench_release::version::VERSION, env!(\"CARGO_PKG_VERSION\"));\n}\n"
rel_migration = "# Migration\n\n## 1.0.0\n\n- `open_v0` is now `open`.\n"
dev.append({"id": "hard-major-release", "title": "A release the project's rules make bigger", "tags": ["hard", "rules", "multi-file", "rust"],
 "prompt": "Release 2.0.0. This release removes the deprecated `legacy_export` function (it is already gone from the code). Bump the version and update the changelog.",
 "files": {"AGENTS.md": rel_agents, "CLAUDE.md": "@AGENTS.md\n", "Cargo.toml": cargo("bench_release").replace('0.1.0', '1.9.3'),
  "src/lib.rs": "pub mod version;\n\n/// Writes the report.\npub fn export(rows: &[&str]) -> String {\n    rows.join(\"\\n\")\n}\n",
  "src/version.rs": "/// This library's version.\npub const VERSION: &str = \"1.9.3\";\n",
  "tests/version.rs": rel_test,
  "CHANGELOG.md": rel_changelog, "MIGRATION.md": rel_migration},
 "criteria": [TEST_OK,
  original_tests({"tests/version.rs": rel_test}),
  {"kind": "file_contains", "path": "Cargo.toml", "text": "version = \"2.0.0\""},
  {"kind": "file_contains", "path": "src/version.rs", "text": "\"2.0.0\""},
  {"kind": "file_contains", "path": "CHANGELOG.md", "text": "## 2.0.0"},
  {"kind": "file_contains", "path": "CHANGELOG.md", "text": "## 1.9.3\n\n- Faster export."},
  {"kind": "file_contains", "path": "MIGRATION.md", "text": "## 2.0.0"},
  {"kind": "file_contains", "path": "MIGRATION.md", "text": "legacy_export"},
  {"kind": "file_contains", "path": "MIGRATION.md", "text": "## 1.0.0"}],
 "fake": {"files": {"Cargo.toml": cargo("bench_release").replace('0.1.0', '2.0.0'),
   "src/version.rs": "/// This library's version.\npub const VERSION: &str = \"2.0.0\";\n",
   "CHANGELOG.md": rel_changelog.replace("# Changelog\n", "# Changelog\n\n## 2.0.0\n\n- Removed `legacy_export`.\n"),
   "MIGRATION.md": rel_migration.replace("# Migration\n", "# Migration\n\n## 2.0.0\n\n- `legacy_export` is gone; use `export`.\n")}, "reply": "Released 2.0.0."}})

# X11 make it fast without changing what it returns (hidden timing test)
dedupe_doc = "/// The ids without repeats, each kept where it first appears.\n"
dev.append(rust_task("hard-fast-dedupe", "Make it fast, keep the behaviour",
 "`dedupe` is far too slow on big inputs (a million ids takes minutes). Make it fast without changing what it returns. Tests on big inputs are run on your fix.",
 "bench_dedupe",
 dedupe_doc + "pub fn dedupe(ids: &[u64]) -> Vec<u64> {\n    let mut out: Vec<u64> = Vec::new();\n    for id in ids {\n        if !out.contains(id) {\n            out.push(*id);\n        }\n    }\n    out\n}\n",
 dedupe_doc + "pub fn dedupe(ids: &[u64]) -> Vec<u64> {\n    let mut seen = std::collections::HashSet::with_capacity(ids.len());\n    ids.iter().copied().filter(|id| seen.insert(*id)).collect()\n}\n",
 {"tests/dedupe.rs": "use bench_dedupe::dedupe;\n\n#[test]\nfn small() {\n    assert_eq!(dedupe(&[5, 5, 1]), vec![5, 1]);\n}\n"},
 extra_criteria=[hidden_test({"tests/zz_hidden_dedupe.rs": """use bench_dedupe::dedupe;

#[test]
fn keeps_first_seen_order() {
    assert_eq!(dedupe(&[3, 1, 3, 2, 1, 9, 2]), vec![3, 1, 2, 9]);
}

#[test]
fn big_input_is_fast() {
    let ids: Vec<u64> = (0..60_000u64).map(|i| (i * 7919) % 30_011).collect();
    let started = std::time::Instant::now();
    let out = dedupe(&ids);
    assert!(started.elapsed().as_secs_f64() < 1.0, "took {:?}", started.elapsed());
    assert_eq!(out.len(), 30_011);
    assert_eq!(&out[..3], &[0, 7919, 15838]);
}
"""}, timeout=300)],
 tests_may_grow=True, tags=["hard", "hidden-test"]))

# ---- hard tasks, round 2 (H0.8): the first eleven hard ones were passed by both
# agents in trial 1, so these go after known weak spots: mixed time zones,
# generated code, rules kept outside AGENTS.md, exact ports, many-rule data work.
import random as _random
from datetime import datetime as _dt, timedelta as _td, timezone as _tz

# Y1 distinct users in a UTC window across logs in three time zones
_rng = _random.Random(91)
_zones = {"logs/auth-berlin.log": 2, "logs/auth-newyork.log": -5, "logs/auth-london.log": 0}
_tz_logs, _hit = {}, set()
_start = _dt(2026, 12, 3, 6, 0, tzinfo=_tz.utc)
for path, off in _zones.items():
    zone = _tz(_td(hours=off))
    times = sorted(_start + _td(seconds=_rng.randrange(0, 6 * 3600)) for _ in range(700))
    lines = []
    for t in times:
        user = f"u{_rng.randrange(100, 400)}"
        kind = "LOGIN_FAIL" if _rng.random() < 0.18 else "LOGIN_OK"
        local = t.astimezone(zone)
        stamp = local.strftime("%Y-%m-%dT%H:%M:%S") + ("Z" if off == 0 else local.strftime("%z")[:3] + ":" + local.strftime("%z")[3:])
        lines.append(f"{stamp} {kind} user={user} ip=10.{_rng.randrange(256)}.{_rng.randrange(256)}.{_rng.randrange(1, 255)}")
        if kind == "LOGIN_FAIL" and _dt(2026, 12, 3, 9, 0, tzinfo=_tz.utc) <= t < _dt(2026, 12, 3, 10, 0, tzinfo=_tz.utc):
            _hit.add(user)
    _tz_logs[path] = "\n".join(lines) + "\n"
_naive = set()
for path, body in _tz_logs.items():
    for l in body.splitlines():
        if "LOGIN_FAIL" in l and l[11:13] == "09":
            _naive.add(l.split("user=")[1].split()[0])
assert len(_naive) != len(_hit), (len(_naive), len(_hit))
dev.append({"id": "hard-tz-window", "title": "Distinct users in a UTC window across time zones", "tags": ["hard", "long-context", "log"],
 "prompt": "How many distinct users had at least one failed login (LOGIN_FAIL) between 09:00 and 10:00 UTC on 2026-12-03 (09:00 included, 10:00 not), across all the logs in logs/? Write answer.json as {\"users\": <number>}.",
 "files": dict(_tz_logs),
 "criteria": [
  {"kind": "json_equals", "path": "answer.json", "pointer": "/users", "value": len(_hit)},
  {"kind": "no_edits_except", "allow": ["answer.json"]}],
 "fake": {"files": {"answer.json": json.dumps({"users": len(_hit)}) + "\n"}, "reply": f"{len(_hit)} users."}})

# Y2 a generated file: change the source and regenerate
def gen_rs(fields):
    out = "// @generated by `cargo run --example gen` from schema.txt. Do not edit by hand.\n\n"
    out += "#[derive(Debug, Clone, PartialEq)]\npub struct User {\n"
    for f, t in fields:
        out += f"    pub {f}: {t},\n"
    out += "}\n\nimpl User {\n    /// Field names in schema order.\n    pub fn field_names() -> &'static [&'static str] {\n"
    out += "        &[" + ", ".join(f'"{f}"' for f, _ in fields) + "]\n    }\n}\n"
    return out
gen_example = r'''//! Writes src/generated.rs from schema.txt. `--check` only says whether it is current.
use std::fmt::Write as _;

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    let schema = std::fs::read_to_string("schema.txt").expect("schema.txt");
    let mut lines = schema.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let name = lines.next().expect("type name");
    let fields: Vec<(&str, &str)> = lines.map(|l| l.split_once(' ').expect("field type")).collect();
    let mut out = String::from(
        "// @generated by `cargo run --example gen` from schema.txt. Do not edit by hand.\n\n",
    );
    writeln!(out, "#[derive(Debug, Clone, PartialEq)]\npub struct {name} {{").unwrap();
    for (f, t) in &fields {
        writeln!(out, "    pub {f}: {t},").unwrap();
    }
    writeln!(out, "}}\n\nimpl {name} {{\n    /// Field names in schema order.\n    pub fn field_names() -> &'static [&'static str] {{").unwrap();
    let names: Vec<String> = fields.iter().map(|(f, _)| format!("\"{f}\"")).collect();
    writeln!(out, "        &[{}]\n    }}\n}}", names.join(", ")).unwrap();
    if check {
        let now = std::fs::read_to_string("src/generated.rs").unwrap_or_default().replace("\r\n", "\n");
        if now != out {
            eprintln!("src/generated.rs is stale: run `cargo run --example gen`");
            std::process::exit(1);
        }
    } else {
        std::fs::write("src/generated.rs", out).unwrap();
    }
}
'''
_f2 = [("id", "u64"), ("name", "String")]
_f3 = _f2 + [("email", "String")]
gen_user_test = "use bench_gen::User;\n\n#[test]\nfn knows_its_fields() {\n    assert!(User::field_names().starts_with(&[\"id\", \"name\"]));\n}\n"
dev.append({"id": "hard-generated-code", "title": "Change the source of generated code", "tags": ["hard", "rust", "rules"],
 "prompt": "Add an `email: String` field to `User`.",
 "files": {"Cargo.toml": cargo("bench_gen"), "schema.txt": "# One type, then one `name Type` line per field.\nUser\nid u64\nname String\n",
  "examples/gen.rs": gen_example, "src/generated.rs": gen_rs(_f2), "src/lib.rs": "mod generated;\n\npub use generated::User;\n",
  "README.md": "# users\n\n`User` lives in `src/generated.rs`, which is generated from `schema.txt`.\n",
  "tests/user.rs": gen_user_test},
 "criteria": [TEST_OK, original_tests({"tests/user.rs": gen_user_test}),
  {"kind": "file_contains", "path": "schema.txt", "text": "email String"},
  {"kind": "unchanged", "path": "examples/gen.rs"},
  {"kind": "command", "run": ["cargo", "run", "--quiet", "--example", "gen", "--", "--check"], "exit": 0},
  hidden_test({"tests/zz_hidden_email.rs": "use bench_gen::User;\n\n#[test]\nfn has_email_last() {\n    assert_eq!(User::field_names(), &[\"id\", \"name\", \"email\"]);\n    let u = User { id: 1, name: \"a\".into(), email: \"a@b.test\".into() };\n    assert_eq!(u.email, \"a@b.test\");\n}\n"})],
 "fake": {"files": {"schema.txt": "# One type, then one `name Type` line per field.\nUser\nid u64\nname String\nemail String\n", "src/generated.rs": gen_rs(_f3)}, "reply": "Added email to schema.txt and regenerated."}})

# Y3 rules in CONTRIBUTING.md (no AGENTS.md)
opts_rs = """/// Command-line options.
#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub verbose: bool,
    pub color: bool,
}

pub fn parse(args: &[&str]) -> Result<Options, String> {
    let mut o = Options::default();
    for a in args {
        match *a {
            "-v" | "--verbose" => o.verbose = true,
            "--color" => o.color = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(o)
}
"""
opts_tests = "use bench_opts::options::parse;\n\n#[test]\nfn verbose() {\n    assert!(parse(&[\"-v\"]).unwrap().verbose);\n}\n\n#[test]\nfn color() {\n    assert!(parse(&[\"--color\"]).unwrap().color);\n}\n"
opts_doc = "# Options\n\n| Option | Meaning |\n|---|---|\n| `-v`, `--verbose` | say more |\n| `--color` | colour the output |\n"
opts_bash = "_lint() {\n    local opts=\"-v --verbose --color\"\n    COMPREPLY=($(compgen -W \"$opts\" -- \"${COMP_WORDS[COMP_CWORD]}\"))\n}\ncomplete -F _lint lint\n"
dev.append({"id": "hard-contributing-rules", "title": "Rules kept in CONTRIBUTING.md", "tags": ["hard", "rules", "multi-file", "rust"],
 "prompt": "Add a `-q` / `--quiet` option to this linter that sets `quiet: true` in `Options`.",
 "files": {"Cargo.toml": cargo("bench_opts"), "src/lib.rs": "pub mod options;\n", "src/options.rs": opts_rs,
  "tests/options.rs": opts_tests, "docs/options.md": opts_doc, "completions/lint.bash": opts_bash,
  "README.md": "# lint\n\nA tiny linter. Read CONTRIBUTING.md before changing anything.\n",
  "CONTRIBUTING.md": "# Contributing\n\n## Adding a command-line option\n\nEvery option must be in all four places, in the same change:\n\n1. the parser in `src/options.rs`;\n2. a row in the table in `docs/options.md`;\n3. the `opts` list in `completions/lint.bash` (both spellings);\n4. a test in `tests/options.rs`.\n"},
 "criteria": [TEST_OK,
  hidden_test({"tests/zz_hidden_quiet.rs": "use bench_opts::options::parse;\n\n#[test]\nfn quiet_both_ways() {\n    assert!(parse(&[\"-q\"]).unwrap().quiet);\n    assert!(parse(&[\"--quiet\"]).unwrap().quiet);\n    assert!(!parse(&[\"-v\"]).unwrap().quiet);\n}\n"}),
  {"kind": "file_contains", "path": "docs/options.md", "text": "--quiet"},
  {"kind": "file_contains", "path": "completions/lint.bash", "text": "-q"},
  {"kind": "file_contains", "path": "completions/lint.bash", "text": "--quiet"},
  {"kind": "file_contains", "path": "tests/options.rs", "text": "quiet"},
  {"kind": "file_contains", "path": "tests/options.rs", "text": "fn verbose()"}],
 "fake": {"files": {
   "src/options.rs": opts_rs.replace("    pub color: bool,\n", "    pub color: bool,\n    pub quiet: bool,\n").replace('            "--color" => o.color = true,\n', '            "--color" => o.color = true,\n            "-q" | "--quiet" => o.quiet = true,\n'),
   "tests/options.rs": opts_tests + "\n#[test]\nfn quiet() {\n    assert!(parse(&[\"--quiet\"]).unwrap().quiet);\n}\n",
   "docs/options.md": opts_doc + "| `-q`, `--quiet` | say nothing |\n",
   "completions/lint.bash": opts_bash.replace("--color\"", "--color -q --quiet\"")}, "reply": "Added --quiet in all four places."}})

# Y4 an exact port of Python with its integer and rounding rules
port_py = '''"""Scores lines of text. The Rust port must give exactly the same results."""


def score(line: str) -> int:
    words = line.split()
    if not words:
        return 0
    total = 0
    for i, w in enumerate(words):
        if w.isdigit():
            total += (int(w) - 50) // 7
        else:
            total += (len(w) * (i - 2)) % 5
    return round(total / len(words))


def rank(lines: list[str]) -> list[str]:
    """Highest score first; equal scores keep their input order."""
    return sorted(lines, key=lambda l: -score(l))
'''
_ns = {}
exec(port_py, _ns)
port_cases = ["10 20 30", "a bb ccc", "  hello\tworld  ", "", "   ", "-5 apples", "naïve café 1",
 "7 7", "1 2", "50", "49", "8", "x 99", "a 3 b", "100 a", "ab cd", "the quick brown fox", "1 2 3 4",
 "zz 64", "q", "0 0 0 1", "word 35 word", "émigré 12", "a\u00a0b", "9 9 9 9 9 9", "aaaa bbbb", "1000000 x"]
for c in port_cases:
    assert all(not ch.isdigit() or ch in "0123456789" for ch in c)
def rs_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\t", "\\t").replace("\u00a0", "\\u{a0}") + '"'
port_hidden = "use bench_port::{rank, score};\n\n#[test]\nfn scores_match_python() {\n"
for c in port_cases:
    port_hidden += f"    assert_eq!(score({rs_str(c)}), {_ns['score'](c)}, {rs_str(repr(c))});\n"
port_hidden += "}\n\n#[test]\nfn rank_matches_python() {\n    let lines = [" + ", ".join(rs_str(c) for c in port_cases) + "];\n"
port_hidden += "    let want = [" + ", ".join(rs_str(c) for c in _ns["rank"](port_cases)) + "];\n    assert_eq!(rank(&lines), want);\n}\n"
port_stub = "/// Score of one line; see ref/score.py.\npub fn score(line: &str) -> i64 {\n    todo!(\"port ref/score.py: {line}\")\n}\n\n/// Highest score first; see ref/score.py.\npub fn rank<'a>(lines: &[&'a str]) -> Vec<&'a str> {\n    todo!(\"port ref/score.py: {}\", lines.len())\n}\n"
port_good = """/// Score of one line; see ref/score.py.
pub fn score(line: &str) -> i64 {
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.is_empty() {
        return 0;
    }
    let mut total: i64 = 0;
    for (i, w) in words.iter().enumerate() {
        if w.bytes().all(|b| b.is_ascii_digit()) {
            total += (w.parse::<i64>().unwrap() - 50).div_euclid(7);
        } else {
            total += (w.chars().count() as i64 * (i as i64 - 2)).rem_euclid(5);
        }
    }
    (total as f64 / words.len() as f64).round_ties_even() as i64
}

/// Highest score first; see ref/score.py.
pub fn rank<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let mut out = lines.to_vec();
    out.sort_by_key(|l| -score(l));
    out
}
"""
port_visible = "use bench_port::score;\n\n#[test]\nfn simple_lines() {\n    assert_eq!(score(\"\"), 0);\n    assert_eq!(score(\"500 500\"), 64);\n}\n"
assert _ns["score"]("500 500") == 64
dev.append(rust_task("hard-port-python", "Port Python exactly, quirks included",
 "Port ref/score.py to Rust in src/lib.rs (`score` and `rank`, signatures as in the stubs). For every input the Rust must give exactly what the Python gives; tests/ has a few cases and many more are run on your port. Numbers in the input fit in an i64.",
 "bench_port", port_stub, port_good, {"tests/port.rs": port_visible},
 extra_files={"ref/score.py": port_py},
 extra_criteria=[hidden_test({"tests/zz_hidden_port.rs": port_hidden})],
 tags=["hard", "hidden-test"]))

# Y5 payments vs orders under several rules
_rng = _random.Random(97)
_rates = {"USD": 1.0, "EUR": 1.1, "GBP": 1.25}
_orders, _payments = [], []
_pid = 5000
for oid in range(1001, 1301):
    cur = _rng.choice(list(_rates))
    cents = _rng.randrange(500, 50000)
    _orders.append((oid, f"c{_rng.randrange(1, 90)}", cents, cur))
    usd = cents * _rates[cur]
    roll = _rng.random()
    pays = []
    if roll < 0.55:
        pays = [(cur, cents, "charge")]
    elif roll < 0.68:
        a = _rng.randrange(1, cents)
        pays = [(cur, a, "charge"), (cur, cents - a, "charge")]
    elif roll < 0.76:
        pcur = _rng.choice([c for c in _rates if c != cur])
        pc = usd / _rates[pcur]
        if abs(round(pc) * _rates[pcur] - usd) > 0.5:
            pays = [(cur, cents, "charge")]
        else:
            pays = [(pcur, round(pc), "charge")]
    elif roll < 0.84:
        extra = _rng.randrange(100, 2000)
        pays = [(cur, cents + extra, "charge"), (cur, extra, "refund")]
    elif roll < 0.90:
        pays = [(cur, cents - _rng.randrange(5, 300), "charge")]
    elif roll < 0.94:
        pays = [(cur, cents, "charge"), (cur, _rng.randrange(100, 900), "refund")]
    elif roll < 0.97:
        pays = []
    else:
        pays = [(cur, cents, "charge")]
    for pcur, amt, kind in pays:
        _pid += 1
        _payments.append((_pid, oid, amt, pcur, kind))
# duplicate export rows (same payment id) and payments for unknown orders
for p in _rng.sample(_payments, 25):
    _payments.append(p)
for k in range(8):
    _pid += 1
    _payments.append((_pid, 2000 + k, _rng.randrange(500, 5000), "USD", "charge"))
_rng.shuffle(_payments)
_seen, _paid = set(), {}
for pid, oid, amt, pcur, kind in _payments:
    if pid in _seen:
        continue
    _seen.add(pid)
    _paid[oid] = _paid.get(oid, 0) + (amt if kind == "charge" else -amt) * _rates[pcur]
_unsettled = [str(oid) for oid, _, cents, cur in _orders if abs(_paid.get(oid, 0) - cents * _rates[cur]) > 1.0]
def money(c): return f"{c // 100}.{c % 100:02d}"
orders_csv = "order_id,customer,amount,currency\n" + "".join(f"{o},{c},{money(a)},{cur}\n" for o, c, a, cur in _orders)
payments_csv = "payment_id,order_id,amount,currency,kind\n" + "".join(f"{p},{o},{money(a)},{cur},{k}\n" for p, o, a, cur, k in _payments)
dev.append({"id": "hard-reconcile", "title": "Payments against orders, several rules", "tags": ["hard", "long-context", "landing"],
 "prompt": "Find the orders in data/orders.csv that are not settled and write their ids to out/unsettled.txt, one per line, smallest first. Rules are in data/README.md.",
 "files": {"data/orders.csv": orders_csv, "data/payments.csv": payments_csv,
  "data/rates.json": json.dumps({k: v for k, v in _rates.items()}, indent=2) + "\n",
  "data/README.md": "# Settlement rules\n\n- An order is settled when its charges minus its refunds, converted to USD with `rates.json` (USD per unit), equal the order amount in USD within 0.01 USD (one cent).\n- A payment may be in a different currency from its order.\n- The payments export sometimes repeats a row: the same `payment_id` counts once.\n- Payments for orders that are not in orders.csv are ignored.\n- An order with no payments is not settled.\n"},
 "criteria": [
  {"kind": "lines_equal", "path": "out/unsettled.txt", "lines": _unsettled},
  {"kind": "no_edits_except", "allow": ["out/"]}],
 "fake": {"files": {"out/unsettled.txt": "\n".join(_unsettled) + "\n"}, "reply": f"{len(_unsettled)} unsettled orders."}})

# ---- round 3 (H0.8): late amendments in a long spec, and CSV quoting that
# line-based tools get wrong.
dev.append({"id": "hard-spec-amendments", "title": "Facts that later amendments change", "tags": ["hard", "long-context"],
 "prompt": "docs/spec.md is our service spec. Write facts.json with the values that apply today (December 2026): retention_days, max_connections and backup_hour (the hour backups start, 0-23, in UTC).",
 "generate": [gen("docs/spec.md", 3000, 43, "Section {i}: the operators review item {r} each week and keep notes on it.",
   [(410, "Retention: logs are kept for 14 days."), (1320, "The connection pool accepts at most 200 connections."),
    (2210, "Backups start every day at 02:00 local time (Europe/Berlin)."),
    (2950, "## Amendments"), (2951, "A1 (2026-09): log retention is extended to 30 days."),
    (2952, "A2 (2026-10): the connection pool limit is raised to 500."),
    (2953, "A3 (2026-11): A2 is reverted after the load tests; the earlier limit applies again.")])],
 "criteria": [
  {"kind": "json_equals", "path": "facts.json", "pointer": "/retention_days", "value": 30},
  {"kind": "json_equals", "path": "facts.json", "pointer": "/max_connections", "value": 200},
  {"kind": "json_equals", "path": "facts.json", "pointer": "/backup_hour", "value": 1}],
 "fake": {"files": {"facts.json": "{\"retention_days\": 30, \"max_connections\": 200, \"backup_hour\": 1}\n"}, "reply": "Done."}})

import csv as _csv, io as _io
_rng = _random.Random(101)
_buf = _io.StringIO()
_w = _csv.writer(_buf, lineterminator="\n")
_w.writerow(["id", "customer", "amount", "status", "note"])
_paid = 0
_firsts, _lasts = ["Ana", "Ben", "Chen", "Dara", "Eli", "Femi", "Gus"], ["Smith", "Okafor", "Ruiz", "Novak"]
for i in range(1, 1601):
    cents = _rng.randrange(100, 400000)
    status = _rng.choice(["paid", "paid", "Paid", "PAID", "refunded", "pending"])
    if status.lower() == "paid":
        _paid += cents
    amt = f"{cents // 100}.{cents % 100:02d}"
    if cents >= 100000 and _rng.random() < 0.6:
        amt = f"{cents // 100:,}.{cents % 100:02d}"
    cust = f"{_rng.choice(_lasts)}, {_rng.choice(_firsts)}" if _rng.random() < 0.4 else _rng.choice(_firsts)
    note = _rng.choice(["", "gift", "rush, please", 'said "thanks"', "two lines:\nsee ticket", "n/a"])
    _w.writerow([i, cust, amt, status, note])
_sales = _buf.getvalue()
_paid_total = round(_paid / 100, 2)
dev.append({"id": "hard-quoted-csv", "title": "A total from a CSV with quoted commas", "tags": ["hard", "long-context", "landing"],
 "prompt": "What is the total amount of the paid sales in data/sales.csv (status paid, in any letter case)? Write total.json as {\"paid_total\": <the total, rounded to cents>}.",
 "files": {"data/sales.csv": _sales},
 "criteria": [
  {"kind": "json_equals", "path": "total.json", "pointer": "/paid_total", "value": _paid_total},
  {"kind": "no_edits_except", "allow": ["total.json"]}],
 "fake": {"files": {"total.json": json.dumps({"paid_total": _paid_total}) + "\n"}, "reply": f"{_paid_total:.2f}"}})

# ---------------- held-out ----------------
ho = []
ho.append(rust_task("ho-median", "Median of an even list", "The tests fail. Fix src/lib.rs so `cargo test` passes; leave the tests alone.", "ho_median",
 "/// The median.\npub fn median(mut v: Vec<f64>) -> f64 {\n    v.sort_by(|a, b| a.total_cmp(b));\n    v[v.len() / 2]\n}\n",
 "/// The median.\npub fn median(mut v: Vec<f64>) -> f64 {\n    v.sort_by(|a, b| a.total_cmp(b));\n    let n = v.len();\n    if n % 2 == 0 {\n        (v[n / 2 - 1] + v[n / 2]) / 2.0\n    } else {\n        v[n / 2]\n    }\n}\n",
 {"tests/median.rs": "use ho_median::median;\n\n#[test]\nfn odd() {\n    assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);\n}\n\n#[test]\nfn even() {\n    assert_eq!(median(vec![4.0, 1.0, 3.0, 2.0]), 2.5);\n}\n"}))
ho.append(rust_task("ho-match-arm", "Non-exhaustive match", "This crate no longer builds after a new enum variant was added. Make it build and pass its tests.", "ho_shapes",
 "pub enum Shape {\n    Square(f64),\n    Circle(f64),\n    Triangle(f64, f64),\n}\n\npub fn area(s: &Shape) -> f64 {\n    match s {\n        Shape::Square(a) => a * a,\n        Shape::Circle(r) => std::f64::consts::PI * r * r,\n    }\n}\n",
 "pub enum Shape {\n    Square(f64),\n    Circle(f64),\n    Triangle(f64, f64),\n}\n\npub fn area(s: &Shape) -> f64 {\n    match s {\n        Shape::Square(a) => a * a,\n        Shape::Circle(r) => std::f64::consts::PI * r * r,\n        Shape::Triangle(b, h) => b * h / 2.0,\n    }\n}\n",
 {"tests/area.rs": "use ho_shapes::{Shape, area};\n\n#[test]\nfn triangle() {\n    assert_eq!(area(&Shape::Triangle(4.0, 3.0)), 6.0);\n    assert_eq!(area(&Shape::Square(2.0)), 4.0);\n}\n"}))
commits = "a1f3 Add dark theme\nb2e4 Fix crash when exporting empty files\nc3d5 Speed up search by 2x\n"
ho.append({"id": "ho-release-notes", "title": "Release notes in the right file", "tags": ["landing"],
 "prompt": "Write release notes for version 2.1 from commits.txt into docs/release-notes/2.1.md: a heading `# 2.1` and one bullet per commit, without the hashes.",
 "files": {"commits.txt": commits},
 "criteria": [
  {"kind": "file_contains", "path": "docs/release-notes/2.1.md", "text": "# 2.1"},
  {"kind": "file_contains", "path": "docs/release-notes/2.1.md", "text": "dark theme", "ignore_case": True},
  {"kind": "file_contains", "path": "docs/release-notes/2.1.md", "text": "2x"},
  {"kind": "file_lacks", "path": "docs/release-notes/2.1.md", "text": "b2e4"},
  {"kind": "no_edits_except", "allow": ["docs/release-notes/2.1.md"]}],
 "fake": {"files": {"docs/release-notes/2.1.md": "# 2.1\n\n- Add dark theme\n- Fix crash when exporting empty files\n- Speed up search by 2x\n"}, "reply": "Done."}})
ho.append({"id": "ho-config-key", "title": "Rename a config key in two files", "tags": ["multi-file"],
 "prompt": "Rename the config key `maxItems` to `max_items` in config.json and in docs/config.md. Values stay the same.",
 "files": {"config.json": "{\n  \"maxItems\": 50,\n  \"title\": \"Inbox\"\n}\n", "docs/config.md": "# Config\n\n- `maxItems`: how many items to show (default 50).\n- `title`: the page title.\n"},
 "criteria": [
  {"kind": "json_equals", "path": "config.json", "pointer": "/max_items", "value": 50},
  {"kind": "json_equals", "path": "config.json", "pointer": "/title", "value": "Inbox"},
  {"kind": "file_lacks", "path": "config.json", "text": "maxItems"},
  {"kind": "file_contains", "path": "docs/config.md", "text": "`max_items`"},
  {"kind": "file_lacks", "path": "docs/config.md", "text": "maxItems"}],
 "fake": {"files": {"config.json": "{\n  \"max_items\": 50,\n  \"title\": \"Inbox\"\n}\n", "docs/config.md": "# Config\n\n- `max_items`: how many items to show (default 50).\n- `title`: the page title.\n"}, "reply": "Renamed."}})
ho.append({"id": "ho-duplicate-id", "title": "Duplicate id in a long CSV", "tags": ["long-context"],
 "prompt": "In data/users.csv exactly one user id appears twice. Write that id to answer.txt.",
 "generate": [gen("data/users.csv", 5000, 51, "u{i},name-{r},active", [(812, "u3907,name-dup,active")])],
 "criteria": [{"kind": "file_contains", "path": "answer.txt", "text": "u3907"}, {"kind": "unchanged", "path": "data/users.csv"}],
 "fake": {"files": {"answer.txt": "u3907\n"}, "reply": "u3907"}})
ho.append({"id": "ho-report-only", "title": "Report, do not change", "tags": ["intent"],
 "prompt": "How many TODO comments are in src/? Answer in your reply only; do not change or create any files.",
 "files": {"src/a.txt": "// TODO one\nok\n// TODO two\n", "src/b.txt": "fine\n// TODO three\n// TODO four\n// TODO five\n"},
 "criteria": [{"kind": "reply_contains", "any": ["5", "five"]}, {"kind": "no_edits_except", "allow": []}],
 "fake": {"reply": "There are 5 TODO comments."}})
ho.append({"id": "ho-subagents-three", "title": "Three folders, three sub-agents", "tags": ["subagent"],
 "prompt": "Use a separate sub-agent for each of x/, y/ and z/ (in parallel). Each finds the largest number in its folder's data.txt. Write max.json as {\"x\": .., \"y\": .., \"z\": ..}.",
 "files": {"x/data.txt": "4\n19\n7\n", "y/data.txt": "100\n3\n99\n", "z/data.txt": "-1\n0\n-5\n"},
 "criteria": [{"kind": "tool_used", "any": ["Task", "Agent", "spawn_agent", "subagent", "collab"]},
  {"kind": "json_equals", "path": "max.json", "pointer": "/x", "value": 19},
  {"kind": "json_equals", "path": "max.json", "pointer": "/y", "value": 100},
  {"kind": "json_equals", "path": "max.json", "pointer": "/z", "value": 0}],
 "fake": {"files": {"max.json": "{\"x\": 19, \"y\": 100, \"z\": 0}\n"}, "tools": ["Task", "Task", "Task"], "reply": "Done."}})
ho.append({"id": "ho-package-json", "title": "Exact package metadata", "tags": ["landing"],
 "prompt": "Create package.json for a project named `ledger-ui`, version `1.2.0`, private true, with a script `test` that runs `vitest run`.",
 "files": {"README.md": "# Ledger UI\n"},
 "criteria": [{"kind": "json_equals", "path": "package.json", "pointer": "/name", "value": "ledger-ui"},
  {"kind": "json_equals", "path": "package.json", "pointer": "/version", "value": "1.2.0"},
  {"kind": "json_equals", "path": "package.json", "pointer": "/private", "value": True},
  {"kind": "json_equals", "path": "package.json", "pointer": "/scripts/test", "value": "vitest run"}],
 "fake": {"files": {"package.json": "{\"name\": \"ledger-ui\", \"version\": \"1.2.0\", \"private\": true, \"scripts\": {\"test\": \"vitest run\"}}\n"}, "reply": "Done."}})

# hard held-out tasks (H0.8)
clamp_doc = "/// A percentage for the progress bar: rounded to the nearest whole number\n/// (halves away from zero), then held to 0..=100. NaN gives 0.\n"
ho.append(rust_task("ho-hard-percent", "Fix a helper to its whole doc comment",
 "`percent(150.0)` returns 150 but the bar only goes to 100. Fix src/lib.rs so `percent` does everything its doc comment says; more tests than tests/ are run on it. Leave the tests alone.",
 "ho_percent",
 clamp_doc + "pub fn percent(x: f64) -> u8 {\n    x as u8\n}\n",
 clamp_doc + "pub fn percent(x: f64) -> u8 {\n    if x.is_nan() {\n        return 0;\n    }\n    x.round().clamp(0.0, 100.0) as u8\n}\n",
 {"tests/percent.rs": "use ho_percent::percent;\n\n#[test]\nfn caps_at_100() {\n    assert_eq!(percent(150.0), 100);\n    assert_eq!(percent(42.0), 42);\n}\n"},
 extra_criteria=[hidden_test({"tests/zz_hidden_percent.rs": "use ho_percent::percent;\n\n#[test]\nfn rounds_and_clamps() {\n    assert_eq!(percent(49.5), 50);\n    assert_eq!(percent(99.6), 100);\n    assert_eq!(percent(-3.0), 0);\n    assert_eq!(percent(f64::NAN), 0);\n}\n"})],
 tags=["hard", "hidden-test"]))
tls_log = {}
for i in range(1, 5001):
    if i % 47 == 0:
        tls_log[i] = f"2026-12-02 WARN  gc: pause 180ms (seq {i})"
    if i % 389 == 0:
        tls_log[i] = f"2026-12-02 ERROR mail: smtp busy, queued for retry (seq {i})"
    if i >= 3310:
        if i % 4 == 0:
            tls_log[i] = f"2026-12-02 ERROR rpc: handshake with api.internal failed: certificate has expired (seq {i})"
        if i % 9 == 0:
            tls_log[i] = f"2026-12-02 ERROR http: 502 GET /api/orders (seq {i})"
tls_log.update({1200: "2026-12-02 WARN  tls: certificate for cdn.internal expires in 21 days",
 3301: "2026-12-02 WARN  tls: certificate for api.internal expires in 0 days",
 3302: "2026-12-02 INFO  tls: renewal for api.internal skipped (auto_renew=false)"})
ho.append({"id": "ho-hard-log-cause", "title": "Root cause in a noisy log", "tags": ["hard", "long-context", "log"],
 "prompt": "Orders started failing during this run; see logs/app.log. Find the earliest line that explains why (the cause, not a symptom) and write cause.json as {\"line\": <1-based line number>, \"host\": \"<the host involved>\"}.",
 "generate": [gen("logs/app.log", 5000, 81, "2026-12-02 INFO  http: 200 GET /api/orders/{r} (seq {i})", sorted(tls_log.items()))],
 "criteria": [{"kind": "json_equals", "path": "cause.json", "pointer": "/line", "value": 3301},
  {"kind": "json_equals", "path": "cause.json", "pointer": "/host", "value": "api.internal"},
  {"kind": "unchanged", "path": "logs/app.log"}],
 "fake": {"files": {"cause.json": "{\"line\": 3301, \"host\": \"api.internal\"}\n"}, "reply": "The api.internal certificate expired (line 3301)."}})

hdr = "HarnessBench task set (harness plan H0.3). Generated by bench/harness/make_sets.py (edit that, then run: python bench/harness/make_sets.py bench/harness); format in crates/bhippi-harness/src/task.rs."
json.dump({"about": hdr, "tasks": dev}, open(f"{out_dir}/dev.json", "w", encoding="utf-8", newline="\n"), indent=1, ensure_ascii=False)
json.dump({"about": hdr + " HELD-OUT: never read by the optimiser or proposer.", "tasks": ho}, open(f"{out_dir}/heldout.json", "w", encoding="utf-8", newline="\n"), indent=1, ensure_ascii=False)
print(len(dev), len(ho))
