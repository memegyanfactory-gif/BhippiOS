//! Tries one media tool by hand, without the app:
//! `cargo run -p bhippi-media --example try_tool -- <folder> <tool> <args.json> <out prefix>`
//! prints the answer and saves its pictures as `<out prefix>-0.png`, …
//! The file holds one call, or a list of calls made one after the other. A
//! tool that says it has not finished is called again, as an agent would.

use bhippi_media::{Place, call, files};
use serde_json::Value;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [folder, tool, args, out] = a.as_slice() else {
        return Err("give a folder, a tool, a file with its arguments and an out prefix".into());
    };
    let calls: Vec<Value> = match serde_json::from_str(&std::fs::read_to_string(args)?)? {
        Value::Array(all) => all,
        one => vec![one],
    };
    let place = Place::new(folder);
    let mut n = 0;
    for mut args in calls {
        loop {
            let start = std::time::Instant::now();
            let answer = call(tool, &args, &place).ok_or("no such tool")??;
            println!("{}{}", answer.words, serde_json::to_string_pretty(&answer.facts)?);
            for s in &answer.shown {
                let path = format!("{out}-{n}.png");
                std::fs::write(&path, files::png(&s.pic)?)?;
                println!("{path} ({} by {}): {}", s.pic.w, s.pic.h, s.caption);
                n += 1;
            }
            println!("{} ms", start.elapsed().as_millis());
            if !answer.facts.contains_key("go_on") {
                break;
            }
            args.as_object_mut().map(|a| a.remove("commands"));
        }
    }
    Ok(())
}
