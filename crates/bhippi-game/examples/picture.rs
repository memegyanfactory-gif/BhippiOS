//! The picture tools from a terminal, for trying them on real renders:
//! `picture check <file>` or `picture compare <reference> <render> [panels] [sheet.png]`.

use bhippi_game::picture;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let load = |p: &String| image::open(p).unwrap_or_else(|e| panic!("{p}: {e}")).to_rgba8();
    match args.first().map(String::as_str) {
        Some("check") if args.len() == 2 => {
            println!("{}", serde_json::to_string_pretty(&picture::check(&load(&args[1]))).unwrap());
        }
        Some("compare") if args.len() >= 3 => {
            let (a, b) = (load(&args[1]), load(&args[2]));
            let panels = args.get(3).and_then(|n| n.parse().ok()).unwrap_or(1);
            println!(
                "{}",
                serde_json::to_string_pretty(&picture::compare(&a, &b, panels)).unwrap()
            );
            if let Some(out) = args.get(4) {
                picture::side_by_side(&a, &b, 1024).save(out).unwrap();
            }
        }
        _ => eprintln!(
            "picture check <file> | picture compare <reference> <render> [panels] [sheet.png]"
        ),
    }
}
