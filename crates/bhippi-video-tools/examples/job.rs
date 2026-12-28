//! Uses the tools on a project the way a chat does, and keeps what it gets:
//!
//! `job <project> <folder for the pictures> <script>`
//!
//! Each line of the script is a tool's name and its settings as JSON; a line
//! that begins with `#` is left out. `chat 2` goes on as another chat.

#[allow(dead_code)]
#[path = "../src/tests/plain.rs"]
mod plain;

use std::io::{BufWriter, stdin, stdout};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;
use bhippi_film::glance::{self, Glances};
use bhippi_film::host::Program;
use bhippi_mcp::rpc::{Caller, ToolSet as _};
use bhippi_media::Place;
use bhippi_video_tools::VideoTools;
use serde_json::Value;

const LOOK: &str = "--video-look";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == LOOK) {
        return glance::serve(stdin().lock(), BufWriter::new(stdout()));
    }
    let [project, out, script] = &args[..] else {
        eprintln!("job <project> <folder for the pictures> <script>");
        std::process::exit(2);
    };
    let program = Program {
        exe: std::env::current_exe().expect("this program has a file"),
        args: vec![LOOK.into()],
        env: Vec::new(),
        limit: Some(25),
        quiet: true,
    };
    let (project, out) = (PathBuf::from(project), PathBuf::from(out));
    std::fs::create_dir_all(&out).expect("a folder for the pictures");
    let place = Arc::new(move |_: &str| Some(Place::new(&project)));
    let videos = Arc::new(plain::Plain::default());
    let tools = VideoTools::new(videos, Arc::new(Glances::new(program)), place);
    let mut caller = Caller { chat_id: Some("1".into()), name: "Venus".into() };
    let script = std::fs::read_to_string(script).expect("a script");
    let lines = script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    for (n, line) in lines.enumerate() {
        let (tool, settings) = line.split_once(char::is_whitespace).unwrap_or((line, "{}"));
        if tool == "chat" {
            caller.chat_id = Some(settings.trim().into());
            continue;
        }
        println!("\n=== {n} {line}");
        let settings: Value = match serde_json::from_str(settings) {
            Ok(settings) => settings,
            Err(e) => {
                println!("not JSON: {e}");
                continue;
            }
        };
        let begun = Instant::now();
        let Some(answer) = tools.call(&caller, tool, &settings) else {
            println!("there is no {tool}");
            continue;
        };
        println!("--- {:?}{}", begun.elapsed(), if answer.is_error { ", refused" } else { "" });
        let mut count = 0;
        for part in &answer.content {
            if part["type"] == "text" {
                println!("{}", part["text"].as_str().unwrap_or_default());
                continue;
            }
            count += 1;
            let end = part["mimeType"].as_str().unwrap_or("image/png").replace("image/", "");
            let file = out.join(format!("{n}-{count}.{end}"));
            let data = part["data"].as_str().unwrap_or_default();
            let bytes = base64::engine::general_purpose::STANDARD.decode(data).unwrap_or_default();
            println!("[picture {}, {} KB]", file.display(), bytes.len() / 1024);
            let _ = std::fs::write(&file, bytes);
        }
    }
    let mut listed = tools.list(&caller);
    let core = listed.len();
    println!("\n{core} listed, {} tokens", bhippi_mcp::budget::tool_tokens(&listed));
    listed.extend(tools.unlisted(&caller));
    println!("{} tools, {} tokens", listed.len(), bhippi_mcp::budget::tool_tokens(&listed));
    for t in &listed {
        println!("  {:>5} {}", bhippi_mcp::budget::tool_tokens(std::slice::from_ref(t)), t["name"]);
    }
    let rule = tools.instructions(&caller).unwrap_or_default();
    println!("  {:>5} guidance", bhippi_mcp::budget::estimate_tokens(&rule));
}
