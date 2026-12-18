//! `cargo xtask <command>`:
//!
//! - `dist [--sign] [--skip-build]`: builds the release app
//!   and the setup stub, then writes `target/dist/`:
//!   `BhippiOS-Setup-<v>.exe` (per-user installer), `BhippiOS-<v>-portable.zip`,
//!   `bhippi-x64.exe` (what the in-app updater downloads), a `.sha256` and
//!   `.sig` next to each, and `SHA256SUMS`. Signs whenever a key is found
//!   (`BHIPPI_SIGNING_KEY`, else `%USERPROFILE%\.bhippi\release-signing.key`);
//!   `--sign` makes the key required.
//! - `keygen`: makes the release-signing key pair (private key to the file
//!   above, never into the repo) and prints the public key to embed in
//!   `crates/bhippi-updater/src/verify.rs`.
//! - `sign <file>...`: writes `<file>.sha256` and `<file>.sig`.
//! - `release <version> [--dry-run] [--skip-checks]`: bumps the workspace
//!   version, runs fmt, clippy and the tests, commits "Release vX.Y.Z" and
//!   tags it locally; prints the push command, never pushes (see `release`).
//! - `icon`: builds the checked-in `.ico` and in-app brand images from the 3D renders (see `icon`).
//! - `hdri`: bakes the 3D viewer's studio HDRIs from `assets/hdri/src/*.exr`.
//! - `codemap [--check]`: writes `docs/CODEMAP.md`, the map of every crate and
//!   file for AI agents (see `codemap`); `--check` fails when it is stale.
//! - `engine-docs [--check]`: writes the agents' engine reference into
//!   `docs/engine/reference/` from the engine itself (G2.25).
//! - `gamebench [--provider claude|codex|gemini] [--only <id>] [--program <exe>] [--score <folder> --brief <id>]`:
//!   runs the GameBench briefs with an agent CLI in fresh folders and scores them (G2.26).
//! - `harness-bench [--agents claude,codex,fake] [--trials N] [--set dev|heldout] [--only ..] [--skip ..]`:
//!   HarnessBench (harness plan H0.4): runs a harness candidate on the task
//!   set and writes scores, a report and raw traces (see `harness`).
//! - `harness-opt eval <name> | new <name> --from <parent> | status | rescore`: the
//!   harness search's runner (H6.2): scores a proposed candidate against the
//!   incumbent and keeps the Pareto frontier.
//! - `tools`: fetches the helper packages Bhippi embeds (the TypeScript 7
//!   checker) into `target/tools/` and checks their SHA-256 (needs `npm`).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use bhippi_updater::verify;

mod codemap;
mod harness;
mod icon;
mod release;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("dist") => dist(&args[1..]),
        Some("keygen") => keygen(),
        Some("sign") => sign_files(&args[1..]),
        Some("release") => release::parse_args(&args[1..])
            .and_then(|(version, options)| release::run(&root(), &version, &options)),
        Some("icon") => icon::make(&root()).map(|path| println!("wrote {}", path.display())),
        Some("codemap") => codemap::run(&root(), &args[1..]),
        Some("hdri") => bake_hdri(&root()),
        Some("tools") => fetch_tools(&root()),
        Some("gamebench") => gamebench(&root(), &args[1..]),
        Some("harness-bench") => harness::bench(&root(), &args[1..]),
        Some("harness-opt") => harness::opt(&root(), &args[1..]),
        Some("engine-docs") => engine_docs(&root(), args.iter().any(|a| a == "--check")),
        _ => Err("usage: cargo xtask dist [--sign] [--skip-build] | keygen | sign <file>... | \
                  release <version> [--dry-run] [--skip-checks] | icon | codemap [--check] | tools | engine-docs [--check] | gamebench | harness-bench | harness-opt"
            .into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

type Result<T = ()> = std::result::Result<T, String>;

/// The Bhippi program GameBench uses: `--program`, else this checkout's
/// debug build, else the installed app.
fn bench_program(args: &[String]) -> Result<PathBuf> {
    let flag =
        args.iter().position(|a| a == "--program").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let built = target_dir().join("debug").join("bhippi.exe");
    let installed = std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("Programs").join("Bhippi OS").join("bhippi.exe"));
    flag.or_else(|| built.is_file().then_some(built))
        .or_else(|| installed.filter(|p| p.is_file()))
        .ok_or_else(|| {
            "no bhippi.exe: build it (cargo build -p bhippi) or pass --program".to_string()
        })
}

/// `cargo xtask gamebench`: each brief in a fresh folder under
/// `target/gamebench/<provider>/`, the agent started there once with the
/// brief and the game tools (`bhippi.exe --game-mcp`), then scored by the
/// engine's own gate. Writes `scores.json` and `SCORES.md`.
fn gamebench(root: &Path, args: &[String]) -> Result {
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let program = bench_program(args)?;
    let player = || {
        let mut o =
            bhippi_game::PlayerOptions::new(&program, bhippi_engine::control::Mode::Headless);
        o.prefix = vec!["--player".into()];
        o
    };
    if let Some(folder) = value("--score") {
        let brief = value("--brief").unwrap_or_else(|| "custom".into());
        let s = bhippi_game::bench::score(&player(), Path::new(&folder), &brief);
        println!("{}", serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?);
        return Ok(());
    }
    let provider = value("--provider").unwrap_or_else(|| "claude".into());
    if !matches!(provider.as_str(), "claude" | "codex" | "gemini") {
        return Err(format!("Use claude, codex or gemini (asked for {provider})"));
    }
    let only = value("--only");
    let out = root.join("target").join("gamebench").join(&provider);
    let mut scores = Vec::new();
    for brief in bhippi_game::bench::expanded_briefs() {
        if only.as_deref().is_some_and(|o| o != brief.id) {
            continue;
        }
        let dir = out.join(&brief.id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mcp = serde_json::json!({ "mcpServers": { "bhippi-game": { "command": program, "args": ["--game-mcp"] } } });
        fs::write(dir.join(".mcp.json"), mcp.to_string()).map_err(|e| e.to_string())?;
        println!("== {} ({} {})", brief.id, brief.size, brief.dimension);
        let started = std::time::Instant::now();
        let exe = if cfg!(windows) { format!("{provider}.cmd") } else { provider.clone() };
        let mut command = Command::new(&exe);
        let prompt = bhippi_game::bench::message(&brief);
        match provider.as_str() {
            "codex" => {
                let path = serde_json::to_string(&program).map_err(|e| e.to_string())?;
                command.args([
                    "exec",
                    "--sandbox",
                    "workspace-write",
                    "-c",
                    &format!("mcp_servers.bhippi-game.command={path}"),
                    "-c",
                    r#"mcp_servers.bhippi-game.args=["--game-mcp"]"#,
                    // Nobody is there to ask: our own game tools are allowed,
                    // as `--allowedTools` does for claude. Nothing else is.
                    "-c",
                    r#"mcp_servers.bhippi-game.default_tools_approval_mode="approve""#,
                    "--skip-git-repo-check",
                    "-",
                ]);
            }
            "gemini" => {
                fs::create_dir_all(dir.join(".gemini")).map_err(|e| e.to_string())?;
                fs::write(dir.join(".gemini/settings.json"), mcp.to_string())
                    .map_err(|e| e.to_string())?;
                command.args([
                    "--approval-mode",
                    "auto_edit",
                    "--allowed-mcp-server-names",
                    "bhippi-game",
                ]);
            }
            _ => {
                command.args([
                    "-p",
                    "--mcp-config",
                    ".mcp.json",
                    "--allowedTools",
                    "mcp__bhippi-game",
                    "Read",
                    "Write",
                    "Edit",
                    "Glob",
                    "Grep",
                ]);
            }
        }
        // The brief goes in as standard input: Windows refuses line breaks in
        // the arguments of a .cmd file. A file ends by itself, so no agent
        // waits for more.
        let brief_file = out.join(format!("{}.prompt.txt", brief.id));
        fs::write(&brief_file, prompt).map_err(|e| e.to_string())?;
        let status = command
            .current_dir(&dir)
            .stdin(fs::File::open(&brief_file).map_err(|e| e.to_string())?)
            .stdout(fs::File::create(dir.join(".agent.log")).map_err(|e| e.to_string())?)
            .status();
        let minutes = started.elapsed().as_secs_f64() / 60.0;
        let exit = status.map_err(|e| format!("could not start {exe}: {e}"))?;
        // What it left is scored either way, and the other briefs still run.
        let mut s = bhippi_game::bench::score(&player(), &dir, &brief.id);
        if !exit.success() {
            s.notes.push(format!("{provider} ended with {exit}; see .agent.log"));
        }
        s.notes.push(format!("{minutes:.1} min"));
        println!("   {} points", s.points);
        // Keep individual results even if the next brief is interrupted or
        // another --only run replaces the summary.
        save_brief_score(&out, &s)?;
        scores.push(s);
    }
    if scores.is_empty() {
        return Err(format!("unknown GameBench brief: {}", only.unwrap_or_default()));
    }
    fs::write(
        out.join("scores.json"),
        serde_json::to_string_pretty(&scores).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::write(out.join("SCORES.md"), bhippi_game::bench::table(&provider, &scores))
        .map_err(|e| e.to_string())?;
    println!("scores in {}", out.display());
    Ok(())
}

fn save_brief_score(out: &Path, score: &bhippi_game::bench::Score) -> Result {
    fs::write(
        out.join(format!("{}.score.json", score.brief)),
        serde_json::to_string_pretty(&[score]).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

#[test]
fn gamebench_keeps_both_single_brief_results() {
    let out = std::env::temp_dir().join(format!("bench-scores-{}", std::process::id()));
    fs::create_dir_all(&out).unwrap();
    for id in ["orchard", "lane-runner"] {
        let score = bhippi_game::bench::Score { brief: id.into(), ..Default::default() };
        save_brief_score(&out, &score).unwrap();
    }
    for id in ["orchard", "lane-runner"] {
        let file = out.join(format!("{id}.score.json"));
        let result: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(result[0]["brief"], id);
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(out).unwrap();
}

/// `cargo xtask engine-docs`: the reference agents read (the same text
/// `engine_docs` serves), so it can be read without Bhippi running.
fn engine_docs(root: &Path, check: bool) -> Result {
    let dir = root.join("docs/engine/reference");
    let topics = [
        "index",
        "components",
        "files",
        "scripts",
        "recipes",
        "graphs",
        "nodes",
        "game",
        "scene",
        "ui",
        "plan",
    ];
    let mut files: Vec<(String, String)> = Vec::new();
    for t in topics {
        let ext = if matches!(t, "game" | "scene" | "ui" | "plan") {
            "schema.json"
        } else if t == "scripts" {
            "d.ts"
        } else {
            "md"
        };
        let name = if t == "scripts" { "engine.d.ts".to_string() } else { format!("{t}.{ext}") };
        files.push((name, bhippi_game::docs::topic(t)));
    }
    let list = bhippi_game::docs::topic("components");
    for line in list.lines() {
        if let Some(name) = line.strip_prefix("- ").and_then(|l| l.split(':').next()) {
            files.push((format!("components/{name}.md"), bhippi_game::docs::topic(name)));
        }
    }
    let mut stale = Vec::new();
    for (name, text) in &files {
        let path = dir.join(name);
        let text = format!("{}\n", text.trim_end());
        if check {
            if fs::read_to_string(&path).map(|t| t.replace("\r\n", "\n")).ok().as_deref()
                != Some(text.as_str())
            {
                stale.push(name.clone());
            }
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&path, text).map_err(|e| e.to_string())?;
    }
    if check && !stale.is_empty() {
        return Err(format!(
            "docs/engine/reference is stale ({}); run cargo xtask engine-docs",
            stale.join(", ")
        ));
    }
    println!(
        "{} {} files in {}",
        if check { "checked" } else { "wrote" },
        files.len(),
        dir.display()
    );
    Ok(())
}

/// The TypeScript checker package `bhippi-game` embeds (see its build.rs).
const TS_PACKAGE: &str = "@typescript/typescript-win32-x64@7.0.2";
const TS_FILE: &str = "typescript-typescript-win32-x64-7.0.2.tgz";
const TS_SHA256: &str = "61fc4e141d2bc687db580e71bbfa63b9c209f0310645d82ca1b457eb3a24fd19";

/// `cargo xtask tools`: fetches the embedded helper packages with `npm pack`
/// into `target/tools/` and checks their SHA-256.
fn fetch_tools(root: &Path) -> Result {
    use sha2::{Digest, Sha256};
    let dir = root.join("target/tools/typescript-7.0.2");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(TS_FILE);
    if !file.is_file() {
        let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
        run(Command::new(npm).current_dir(&dir).args(["pack", TS_PACKAGE, "--silent"]))?;
    }
    let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let hash = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
    if hash != TS_SHA256 {
        return Err(format!("{} has SHA-256 {hash}, expected {TS_SHA256}", file.display()));
    }
    println!("{} ok ({} bytes)", file.display(), bytes.len());
    Ok(())
}

/// `cargo xtask hdri`: bakes `assets/hdri/src/<name>_4k.exr` (not committed)
/// into `assets/hdri/<name>.bhdr` (512×256 RGBE, committed) for each
/// built-in lighting set.
fn bake_hdri(root: &Path) -> Result {
    use bhippi_formats::hdri;
    for (name, _) in hdri::BUILT_IN {
        let src = root.join("assets/hdri/src").join(format!("{name}_4k.exr"));
        let env = hdri::Equirect::from_exr(&src)?;
        let baked = env.resized(hdri::BAKED_W, hdri::BAKED_H);
        let out = root.join("assets/hdri").join(format!("{name}.bhdr"));
        fs::write(&out, hdri::encode_baked(&baked))
            .map_err(|e| format!("{}: {e}", out.display()))?;
        println!(
            "wrote {} ({}×{} from {}×{})",
            out.display(),
            baked.width,
            baked.height,
            env.width,
            env.height
        );
    }
    Ok(())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default()
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root().join("target"), PathBuf::from)
}

fn key_file() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join(".bhippi").join("release-signing.key"))
}

/// The private key seed (hex), from the environment or the key file.
fn signing_key() -> Option<String> {
    if let Ok(key) = std::env::var("BHIPPI_SIGNING_KEY")
        && !key.trim().is_empty()
    {
        return Some(key.trim().to_string());
    }
    let text = fs::read_to_string(key_file()?).ok()?;
    Some(text.trim().to_string())
}

fn keygen() -> Result {
    let path = key_file().ok_or("no USERPROFILE")?;
    if path.exists() {
        return Err(format!(
            "{} already exists; delete it first to make a new key",
            path.display()
        ));
    }
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
    let seed_hex = hex::encode(seed);
    let public = verify::public_key_hex(&seed_hex).ok_or("bad key")?;
    fs::create_dir_all(path.parent().ok_or("no parent")?).map_err(|e| e.to_string())?;
    fs::write(&path, format!("{seed_hex}\n")).map_err(|e| e.to_string())?;
    println!("private key: {}", path.display());
    println!("public key:  {public}");
    println!("Put the public key in crates/bhippi-updater/src/verify.rs (PUBLIC_KEY_HEX)");
    println!("and the private key's contents in the repo secret BHIPPI_SIGNING_KEY.");
    Ok(())
}

/// Writes `<file>.sha256` (and `<file>.sig` with a key). Returns the hash.
fn hash_and_sign(file: &Path, key: Option<&str>) -> Result<String> {
    let name = file.file_name().and_then(|n| n.to_str()).ok_or("bad file name")?.to_string();
    let hash = verify::sha256_file(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let with_ext = |ext: &str| file.with_file_name(format!("{name}.{ext}"));
    fs::write(with_ext("sha256"), format!("{hash}  {name}\n")).map_err(|e| e.to_string())?;
    if let Some(key) = key {
        let signature =
            verify::sign(key, &name, &hash).ok_or("the signing key is not 64 hex characters")?;
        // Refuse to publish what the app would reject.
        verify::verify_signature(verify::PUBLIC_KEY_HEX, &name, &hash, &signature).map_err(|_| {
            "the signing key does not match PUBLIC_KEY_HEX in crates/bhippi-updater/src/verify.rs"
                .to_string()
        })?;
        fs::write(with_ext("sig"), format!("{signature}\n")).map_err(|e| e.to_string())?;
    }
    Ok(hash)
}

fn sign_files(files: &[String]) -> Result {
    let key = signing_key().ok_or("no signing key (BHIPPI_SIGNING_KEY or the key file)")?;
    for file in files {
        hash_and_sign(Path::new(file), Some(&key))?;
        println!("signed {file}");
    }
    Ok(())
}

fn run(command: &mut Command) -> Result {
    let status = command.status().map_err(|e| format!("could not run {command:?}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{command:?} failed: {status}")) }
}

fn dist(args: &[String]) -> Result {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let (must_sign, skip_build) = (flag("--sign"), flag("--skip-build"));
    let key = signing_key();
    if must_sign && key.is_none() {
        return Err("--sign: no key in BHIPPI_SIGNING_KEY or the key file".into());
    }

    if !skip_build {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        // Jobs come from .cargo/config.toml (kept low on purpose).
        run(Command::new(cargo).current_dir(root()).args([
            "build",
            "--release",
            "-p",
            "bhippi",
            "-p",
            "bhippi-installer",
        ]))?;
    }
    let release = target_dir().join("release");
    let app = release.join("bhippi.exe");
    let stub = release.join("bhippi-setup.exe");
    for file in [&app, &stub] {
        if !file.is_file() {
            return Err(format!("{} is missing; build first", file.display()));
        }
    }

    let out = target_dir().join("dist");
    if out.exists() {
        fs::remove_dir_all(&out).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;

    // The portable zip, which is also the installer's payload.
    let portable = out.join(format!("BhippiOS-{VERSION}-portable.zip"));
    {
        let mut zip = zip::ZipWriter::new(File::create(&portable).map_err(|e| e.to_string())?);
        let deflate = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        add(&mut zip, "bhippi.exe", &app, deflate)?;
        zip.finish().map_err(|e| e.to_string())?;
    }

    let setup = out.join(format!("BhippiOS-Setup-{VERSION}.exe"));
    bhippi_installer::payload::build(&stub, &portable, &setup).map_err(|e| e.to_string())?;
    let updater_exe = out.join(bhippi_updater::UPDATE_ASSET);
    fs::copy(&app, &updater_exe).map_err(|e| e.to_string())?;

    let mut sums = String::new();
    for file in [&setup, &portable, &updater_exe] {
        let hash = hash_and_sign(file, key.as_deref())?;
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        sums.push_str(&format!("{hash}  {name}\n"));
    }
    fs::write(out.join("SHA256SUMS"), sums).map_err(|e| e.to_string())?;

    println!("Bhippi OS {VERSION} -> {}", out.display());
    for entry in fs::read_dir(&out).map_err(|e| e.to_string())?.flatten() {
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        println!("  {:>12}  {}", size, entry.file_name().to_string_lossy());
    }
    if key.is_none() {
        println!("(unsigned: no signing key found; the app refuses unsigned updates)");
    }
    Ok(())
}

fn add(
    zip: &mut zip::ZipWriter<File>,
    name: &str,
    source: &Path,
    options: zip::write::SimpleFileOptions,
) -> Result {
    zip.start_file(name, options).map_err(|e| e.to_string())?;
    let mut input = File::open(source).map_err(|e| format!("{}: {e}", source.display()))?;
    io::copy(&mut input, zip).map_err(|e| e.to_string())?;
    zip.flush().map_err(|e| e.to_string())
}
