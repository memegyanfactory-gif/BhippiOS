//! `cargo xtask codemap`: writes `docs/CODEMAP.md`, a map of the whole code
//! base for AI agents (and people): every crate with what it is for, every
//! Rust file with its purpose (its first `//!` line), its size, and the main
//! public items it defines. An agent reads this one file to know where
//! things live instead of opening files to find out. Regenerate it after
//! adding, moving or renaming files (the check in CI-free form:
//! `cargo xtask codemap --check` fails when it is out of date).

use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;

/// Where the map is written, from the repo root.
const OUT: &str = "docs/CODEMAP.md";
/// Public items listed per file, at most.
const ITEMS_SHOWN: usize = 10;

pub fn run(root: &Path, args: &[String]) -> Result {
    let text = render(root)?;
    let out = root.join(OUT);
    if args.iter().any(|a| a == "--check") {
        let current = fs::read_to_string(&out).unwrap_or_default();
        return if normalise(&current) == normalise(&text) {
            println!("{OUT} is up to date");
            Ok(())
        } else {
            Err(format!("{OUT} is out of date: run `cargo xtask codemap`"))
        };
    }
    fs::write(&out, text).map_err(|e| format!("{OUT}: {e}"))?;
    println!("wrote {}", out.display());
    Ok(())
}

fn normalise(s: &str) -> String {
    s.replace("\r\n", "\n")
}

/// One crate (or the app, or xtask): its folder, name and description.
struct Unit {
    dir: PathBuf,
    name: String,
    about: String,
}

fn units(root: &Path) -> Vec<Unit> {
    let mut dirs: Vec<PathBuf> = vec![root.join("app")];
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        let mut crates: Vec<PathBuf> =
            entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        crates.sort();
        dirs.extend(crates);
    }
    dirs.push(root.join("xtask"));
    dirs.into_iter()
        .filter(|d| d.join("Cargo.toml").is_file())
        .map(|dir| {
            let manifest = fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
            let field = |key: &str| {
                manifest.lines().find_map(|l| {
                    let l = l.trim();
                    l.strip_prefix(key)
                        .map(str::trim_start)
                        .and_then(|r| r.strip_prefix('='))
                        .map(|r| r.trim().trim_matches('"').to_string())
                })
            };
            let name = field("name").unwrap_or_else(|| file_name(&dir));
            let entry =
                ["src/lib.rs", "src/main.rs"].iter().map(|f| dir.join(f)).find(|p| p.is_file());
            let about = field("description")
                .or_else(|| entry.and_then(|p| purpose(&fs::read_to_string(p).unwrap_or_default())))
                .unwrap_or_default();
            Unit { dir, name, about }
        })
        .collect()
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A file's purpose: its leading `//!` doc comment, up to the first blank
/// doc line, as one line (at most ~200 characters).
pub fn purpose(source: &str) -> Option<String> {
    let mut parts = Vec::new();
    for line in source.lines() {
        let t = line.trim_start();
        if let Some(doc) = t.strip_prefix("//!") {
            let doc = doc.trim();
            if doc.is_empty() {
                if parts.is_empty() {
                    continue;
                }
                break;
            }
            parts.push(doc.to_string());
        } else if t.is_empty() || t.starts_with("#![") {
            if !parts.is_empty() {
                break;
            }
        } else {
            break;
        }
    }
    let mut text = parts.join(" ");
    if text.is_empty() {
        return None;
    }
    if text.chars().count() > 200 {
        text = text.chars().take(197).collect::<String>() + "...";
    }
    Some(text)
}

/// The public items a file defines at its top level (`pub fn`, `pub struct`,
/// `pub enum`, `pub trait`, `pub mod`, `pub type`, `pub const`), in order.
pub fn public_items(source: &str) -> Vec<String> {
    let mut items = Vec::new();
    for line in source.lines() {
        // Top level only: no indentation.
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let rest = line
            .strip_prefix("pub ")
            .or_else(|| line.strip_prefix("pub(crate) "))
            .or_else(|| line.strip_prefix("pub(super) "));
        let Some(rest) = rest else { continue };
        let rest = rest.trim_start_matches("async ").trim_start_matches("unsafe ");
        for kind in ["fn ", "struct ", "enum ", "trait ", "mod ", "type ", "const "] {
            if let Some(name) = rest.strip_prefix(kind) {
                let name: String =
                    name.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !name.is_empty() {
                    items.push(format!("{} {name}", kind.trim_end()));
                }
                break;
            }
        }
    }
    items
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for entry in entries.filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_dir() {
                if file_name(&p) != "target" {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn render(root: &Path) -> Result<String> {
    let mut md = String::new();
    md.push_str("# Code map\n\n");
    md.push_str(
        "Generated by `cargo xtask codemap` — do not edit by hand; regenerate after adding, \
         moving or renaming files. For AI agents: read this first to find where things live, \
         then open only the files you need. Plans: see `AGENTS.md`.\n\n",
    );
    let units = units(root);
    md.push_str("## Crates\n\n| Crate | Folder | What it is |\n|---|---|---|\n");
    for u in &units {
        let rel = rel(root, &u.dir);
        md.push_str(&format!("| `{}` | `{rel}` | {} |\n", u.name, u.about.replace('|', "\\|")));
    }
    md.push('\n');
    for u in &units {
        md.push_str(&format!("## `{}` — `{}`\n\n", u.name, rel(root, &u.dir)));
        if !u.about.is_empty() {
            md.push_str(&format!("{}\n\n", u.about));
        }
        md.push_str("| File | Lines | Purpose | Main public items |\n|---|---|---|---|\n");
        for file in rust_files(&u.dir) {
            let source = fs::read_to_string(&file).unwrap_or_default();
            let lines = source.lines().count();
            let what = purpose(&source).unwrap_or_default().replace('|', "\\|");
            let items = public_items(&source);
            let mut shown: Vec<String> =
                items.iter().take(ITEMS_SHOWN).map(|i| format!("`{}`", i.trim())).collect();
            if items.len() > ITEMS_SHOWN {
                shown.push(format!("+{} more", items.len() - ITEMS_SHOWN));
            }
            md.push_str(&format!(
                "| `{}` | {lines} | {what} | {} |\n",
                rel(&u.dir, &file),
                shown.join(", ")
            ));
        }
        md.push('\n');
    }
    md.push_str("## Other folders\n\n");
    for (dir, what) in [
        ("docs/", "Plans and guides (`AGENTS.md` lists which plan covers what)"),
        ("spikes/", "Engine phase G0 measurements (own workspace, never shipped)"),
        ("scripts/", "Publishing and recording helpers (PowerShell)"),
        (".github/workflows/", "CI (fmt, clippy, tests, smoke) and the tag-driven release"),
    ] {
        if root.join(dir).exists() {
            md.push_str(&format!("- `{dir}` — {what}\n"));
        }
    }
    Ok(md)
}

fn rel(base: &Path, p: &Path) -> String {
    p.strip_prefix(base).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purpose_is_the_first_doc_paragraph() {
        let src = "//! The usage ring.\n//! Shows limits.\n//!\n//! Details.\nuse x;\n";
        assert_eq!(purpose(src).as_deref(), Some("The usage ring. Shows limits."));
        assert_eq!(purpose("use x;\n"), None);
    }

    #[test]
    fn public_items_are_top_level_only() {
        let src = "pub fn a() {}\n    pub fn inner() {}\npub(crate) struct B;\npub async fn c() {}\nfn d() {}\n";
        let items = public_items(src);
        assert_eq!(items.len(), 3, "{items:?}");
        assert!(items[0].contains("fn a"));
        assert!(items[1].contains("struct B"));
        assert!(items[2].contains("fn c"));
    }
}
