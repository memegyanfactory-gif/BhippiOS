//! `cargo xtask release <version> [--dry-run] [--skip-checks]`:
//!
//! 1. checks the version (semver, newer than the workspace's), that the
//!    working tree is clean and that the tag does not exist yet;
//! 2. writes the version into `[workspace.package]` in `Cargo.toml` and into
//!    the workspace's own packages in `Cargo.lock`;
//! 3. runs `cargo fmt --all -- --check`, `cargo clippy --workspace
//!    --all-targets -- -D warnings` and `cargo test --workspace` (unless
//!    `--skip-checks`); if any fails, both files are put back;
//! 4. commits them as "Release vX.Y.Z" and creates the annotated tag
//!    `vX.Y.Z` locally;
//! 5. prints the push command. It never pushes.
//!
//! `--dry-run` only reads: it prints the version change, the lines that
//! would change and the steps, and touches nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Options {
    pub dry_run: bool,
    pub skip_checks: bool,
}

pub fn parse_args(args: &[String]) -> Result<(String, Options), String> {
    let mut version = None;
    let mut options = Options { dry_run: false, skip_checks: false };
    for arg in args {
        match arg.as_str() {
            "--dry-run" => options.dry_run = true,
            "--skip-checks" => options.skip_checks = true,
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            v if version.is_none() => version = Some(v.trim_start_matches('v').to_string()),
            extra => return Err(format!("unexpected argument {extra}")),
        }
    }
    let version =
        version.ok_or("usage: cargo xtask release <version> [--dry-run] [--skip-checks]")?;
    Ok((version, options))
}

/// The version in `[workspace.package]`.
pub fn workspace_version(cargo_toml: &str) -> Option<String> {
    let mut in_section = false;
    for line in cargo_toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[workspace.package]";
            continue;
        }
        if in_section && let Some(value) = key_value(trimmed, "version") {
            return Some(value);
        }
    }
    None
}

/// `key = "value"` → value.
fn key_value(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim();
    let value = rest.strip_prefix('"')?;
    Some(value[..value.find('"')?].to_string())
}

/// `Cargo.toml` with `[workspace.package]`'s version set to `new`.
pub fn bump_cargo_toml(cargo_toml: &str, new: &str) -> Result<String, String> {
    let mut in_section = false;
    let mut done = false;
    let mut out = Vec::new();
    for line in cargo_toml.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[workspace.package]";
        } else if in_section && !done && key_value(trimmed, "version").is_some() {
            let indent = &line[..line.len() - line.trim_start().len()];
            let ending = if line.ends_with("\r\n") {
                "\r\n"
            } else if line.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            out.push(format!("{indent}version = \"{new}\"{ending}"));
            done = true;
            continue;
        }
        out.push(line.to_string());
    }
    if done { Ok(out.concat()) } else { Err("no version in [workspace.package]".into()) }
}

/// `Cargo.lock` with the workspace's own packages (those without a
/// `source`, i.e. path packages) at version `old` moved to `new`.
/// Returns the text and how many packages changed.
pub fn bump_cargo_lock(lock: &str, old: &str, new: &str) -> (String, usize) {
    let mut out = String::with_capacity(lock.len());
    let mut changed = 0;
    // Split into `[[package]]` blocks, keeping everything else as it is.
    let mut blocks: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in lock.split_inclusive('\n') {
        if line.trim() == "[[package]]" && !current.is_empty() {
            blocks.push(std::mem::take(&mut current));
        }
        current.push_str(line);
    }
    blocks.push(current);
    for block in blocks {
        let is_package = block.trim_start().starts_with("[[package]]");
        let local = !block.lines().any(|l| l.trim_start().starts_with("source ="));
        let at_old = block.lines().any(|l| key_value(l.trim(), "version").as_deref() == Some(old));
        if is_package && local && at_old {
            let mut replaced = false;
            for line in block.split_inclusive('\n') {
                if !replaced && key_value(line.trim(), "version").as_deref() == Some(old) {
                    out.push_str(&line.replacen(&format!("\"{old}\""), &format!("\"{new}\""), 1));
                    replaced = true;
                } else {
                    out.push_str(line);
                }
            }
            changed += 1;
        } else {
            out.push_str(&block);
        }
    }
    (out, changed)
}

/// Parses `major.minor.patch[-pre]` loosely enough to compare.
fn parse(version: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_string())),
        Some(_) => return None,
        None => (version, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if pre
        .as_deref()
        .is_some_and(|p| !p.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
    {
        return None;
    }
    Some((major, minor, patch, pre))
}

/// Whether `new` is a valid version and newer than `old` (a pre-release is
/// older than its release).
pub fn check_version(old: &str, new: &str) -> Result<(), String> {
    let n =
        parse(new).ok_or_else(|| format!("{new} is not a version like 1.2.3 or 1.2.3-beta.1"))?;
    let o = parse(old).ok_or_else(|| format!("the current version {old} cannot be read"))?;
    let newer = match (n.0, n.1, n.2).cmp(&(o.0, o.1, o.2)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => match (&n.3, &o.3) {
            (None, Some(_)) => true,
            (Some(a), Some(b)) => a > b,
            _ => false,
        },
    };
    if newer { Ok(()) } else { Err(format!("{new} is not newer than the current {old}")) }
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| format!("could not run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn cargo(root: &Path, args: &[&str]) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    println!("  $ cargo {}", args.join(" "));
    // Jobs come from .cargo/config.toml (kept low on purpose).
    let status = Command::new(cargo)
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("cargo {} failed", args.join(" "))) }
}

/// The checks a release must pass, as cargo arguments.
pub const CHECKS: &[&[&str]] = &[
    &["fmt", "--all", "--", "--check"],
    &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
    &["test", "--workspace"],
];

/// Prints the lines that differ between two texts (by position).
fn show_changes(name: &str, before: &str, after: &str) {
    for (a, b) in before.lines().zip(after.lines()) {
        if a != b {
            println!("  {name}: {} -> {}", a.trim(), b.trim());
        }
    }
}

pub fn run(root: &Path, version: &str, options: &Options) -> Result<(), String> {
    let toml_path: PathBuf = root.join("Cargo.toml");
    let lock_path: PathBuf = root.join("Cargo.lock");
    let toml = fs::read_to_string(&toml_path).map_err(|e| format!("Cargo.toml: {e}"))?;
    let lock = fs::read_to_string(&lock_path).map_err(|e| format!("Cargo.lock: {e}"))?;
    let old = workspace_version(&toml).ok_or("no version in [workspace.package]")?;
    check_version(&old, version)?;
    let tag = format!("v{version}");

    let dirty = git(root, &["status", "--porcelain"])?;
    let tag_exists = !git(root, &["tag", "--list", &tag])?.is_empty();
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;

    let new_toml = bump_cargo_toml(&toml, version)?;
    let (new_lock, packages) = bump_cargo_lock(&lock, &old, version);

    println!("Release {old} -> {version} (tag {tag}, branch {branch})");
    show_changes("Cargo.toml", &toml, &new_toml);
    println!("  Cargo.lock: {packages} workspace packages {old} -> {version}");

    let mut problems = Vec::new();
    if !dirty.is_empty() {
        problems
            .push(format!("the working tree has changes; commit or stash them first:\n{dirty}"));
    }
    if tag_exists {
        problems.push(format!("the tag {tag} already exists"));
    }

    if options.dry_run {
        println!("Dry run: nothing was written, run, committed or tagged. A real run would:");
        println!("  write Cargo.toml and Cargo.lock");
        if options.skip_checks {
            println!("  (skip the checks)");
        } else {
            for check in CHECKS {
                println!("  run cargo {}", check.join(" "));
            }
        }
        println!("  git commit -m \"Release {tag}\" (Cargo.toml, Cargo.lock)");
        println!("  git tag -a {tag} -m \"Bhippi OS {version}\"");
        for problem in &problems {
            println!("  would stop: {problem}");
        }
        return Ok(());
    }
    if let Some(problem) = problems.first() {
        return Err(problem.clone());
    }

    fs::write(&toml_path, &new_toml).map_err(|e| format!("Cargo.toml: {e}"))?;
    fs::write(&lock_path, &new_lock).map_err(|e| format!("Cargo.lock: {e}"))?;
    let restore = || {
        let _ = fs::write(&toml_path, &toml);
        let _ = fs::write(&lock_path, &lock);
    };
    if !options.skip_checks {
        for check in CHECKS {
            if let Err(err) = cargo(root, check) {
                restore();
                return Err(format!("{err}; Cargo.toml and Cargo.lock were put back"));
            }
        }
    }
    // The checks may have touched the lock file (cargo keeps it current).
    let commit = git(root, &["add", "Cargo.toml", "Cargo.lock"])
        .and_then(|_| git(root, &["commit", "-m", &format!("Release {tag}")]));
    if let Err(err) = commit {
        restore();
        let _ = git(root, &["reset", "--quiet", "Cargo.toml", "Cargo.lock"]);
        return Err(format!("{err}; Cargo.toml and Cargo.lock were put back"));
    }
    git(root, &["tag", "-a", &tag, "-m", &format!("Bhippi OS {version}")])?;
    println!("Committed \"Release {tag}\" and tagged {tag} (nothing was pushed).");
    println!("To publish it (the release workflow builds on the tag):");
    println!("  git push origin {branch} && git push origin {tag}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = "[workspace]\nmembers = [\"app\"]\n\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace.dependencies]\nserde = { version = \"1\" }\n";

    const LOCK: &str = "version = 4\n\n[[package]]\nname = \"bhippi\"\nversion = \"0.1.0\"\ndependencies = [\n \"serde\",\n]\n\n[[package]]\nname = \"serde\"\nversion = \"0.1.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"abc\"\n\n[[package]]\nname = \"xtask\"\nversion = \"0.1.0\"\n";

    #[test]
    fn reads_and_bumps_the_workspace_version() {
        assert_eq!(workspace_version(TOML).as_deref(), Some("0.1.0"));
        let bumped = bump_cargo_toml(TOML, "0.2.0").unwrap();
        assert_eq!(workspace_version(&bumped).as_deref(), Some("0.2.0"));
        // Dependencies' versions are not touched.
        assert!(bumped.contains("serde = { version = \"1\" }"));
        assert_eq!(bumped.lines().count(), TOML.lines().count());
        let crlf = TOML.replace('\n', "\r\n");
        assert!(bump_cargo_toml(&crlf, "0.2.0").unwrap().contains("version = \"0.2.0\"\r\n"));
        assert!(bump_cargo_toml("[package]\nversion = \"1\"\n", "2.0.0").is_err());
    }

    #[test]
    fn bumps_only_workspace_packages_in_the_lock() {
        let (lock, changed) = bump_cargo_lock(LOCK, "0.1.0", "0.2.0");
        assert_eq!(changed, 2);
        assert!(lock.contains("name = \"bhippi\"\nversion = \"0.2.0\""));
        assert!(lock.contains("name = \"xtask\"\nversion = \"0.2.0\""));
        // A registry crate at the same version stays.
        assert!(lock.contains("name = \"serde\"\nversion = \"0.1.0\""));
        assert!(lock.starts_with("version = 4\n"));
        assert_eq!(lock.len(), LOCK.len());
    }

    #[test]
    fn versions_must_move_forward() {
        assert!(check_version("0.1.0", "0.1.1").is_ok());
        assert!(check_version("0.1.0", "1.0.0").is_ok());
        assert!(check_version("0.2.0-beta.1", "0.2.0").is_ok());
        assert!(check_version("0.2.0-beta.1", "0.2.0-beta.2").is_ok());
        assert!(check_version("0.1.0", "0.1.0").is_err());
        assert!(check_version("0.2.0", "0.1.9").is_err());
        assert!(check_version("0.2.0", "0.2.0-beta.1").is_err());
        assert!(check_version("0.1.0", "1.2").is_err());
        assert!(check_version("0.1.0", "1.2.3.4").is_err());
        assert!(check_version("0.1.0", "1.2.3-").is_err());
    }

    #[test]
    fn arguments() {
        let (v, o) = parse_args(&["v1.2.3".into(), "--dry-run".into()]).unwrap();
        assert_eq!(v, "1.2.3");
        assert!(o.dry_run && !o.skip_checks);
        assert!(parse_args(&[]).is_err());
        assert!(parse_args(&["1.0.0".into(), "--push".into()]).is_err());
    }

    /// The whole flow in a throwaway repository (checks skipped: they would
    /// build the throwaway workspace). Never touches this repository.
    #[test]
    fn commits_and_tags_in_a_temp_repo_without_pushing() {
        let dir = std::env::temp_dir().join(format!("bhippi-release-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let g = |args: &[&str]| git(&dir, args).unwrap();
        g(&["init", "--quiet", "-b", "main"]);
        g(&["config", "user.name", "Bhippi Test"]);
        g(&["config", "user.email", "test@example.invalid"]);
        g(&["config", "commit.gpgsign", "false"]);
        g(&["config", "tag.gpgsign", "false"]);
        fs::write(dir.join("Cargo.toml"), TOML).unwrap();
        fs::write(dir.join("Cargo.lock"), LOCK).unwrap();
        g(&["add", "."]);
        g(&["commit", "--quiet", "-m", "start"]);

        // A dry run changes nothing.
        run(&dir, "0.2.0", &Options { dry_run: true, skip_checks: true }).unwrap();
        assert_eq!(fs::read_to_string(dir.join("Cargo.toml")).unwrap(), TOML);
        assert!(g(&["tag", "--list"]).is_empty());

        run(&dir, "0.2.0", &Options { dry_run: false, skip_checks: true }).unwrap();
        assert_eq!(g(&["log", "-1", "--format=%s"]), "Release v0.2.0");
        assert_eq!(g(&["tag", "--list"]), "v0.2.0");
        let toml = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert_eq!(workspace_version(&toml).as_deref(), Some("0.2.0"));
        assert!(g(&["status", "--porcelain"]).is_empty());
        assert!(g(&["remote"]).is_empty(), "no remote, nothing pushed");

        // The same version again: the tag exists and the version is not newer.
        assert!(run(&dir, "0.2.0", &Options { dry_run: false, skip_checks: true }).is_err());
        // A dirty tree is refused before anything is written.
        fs::write(dir.join("notes.txt"), "x").unwrap();
        assert!(run(&dir, "0.3.0", &Options { dry_run: false, skip_checks: true }).is_err());
        assert_eq!(fs::read_to_string(dir.join("Cargo.toml")).unwrap(), toml);
        let _ = fs::remove_dir_all(&dir);
    }
}
