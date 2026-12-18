# Writes bench/harness/dev.json and heldout.json (HarnessBench, harness plan H0.3).
# Usage: python bench/harness/make_sets.py bench/harness
import json, sys
out_dir = sys.argv[1]

def cargo(name):
    return f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n\n[workspace]\n'

TEST_OK = {"kind": "command", "run": ["cargo", "test", "--quiet"], "exit": 0}

def rust_task(id, title, prompt, name, lib, fixed_lib, tests, extra_files=None, extra_criteria=None, tags=None, fake=True, extra_fake=None):
    files = {"Cargo.toml": cargo(name), "src/lib.rs": lib}
    files.update(tests)
    if extra_files: files.update(extra_files)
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

hdr = "HarnessBench task set (harness plan H0.3). Generated by bench/harness/make_sets.py (edit that, then run: python bench/harness/make_sets.py bench/harness); format in crates/bhippi-harness/src/task.rs."
json.dump({"about": hdr, "tasks": dev}, open(f"{out_dir}/dev.json", "w", encoding="utf-8", newline="\n"), indent=1, ensure_ascii=False)
json.dump({"about": hdr + " HELD-OUT: never read by the optimiser or proposer.", "tasks": ho}, open(f"{out_dir}/heldout.json", "w", encoding="utf-8", newline="\n"), indent=1, ensure_ascii=False)
print(len(dev), len(ho))
