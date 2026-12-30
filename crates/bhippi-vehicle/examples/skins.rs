//! Draws the surfaces of buildings, each as a piece of wall in a low sun:
//! `cargo run -p bhippi-vehicle --example skins -- <folder> [name=#color[,#second[,metres]]]...`

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().ok_or("where to?")?);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut all: Vec<String> = args.collect();
    if all.is_empty() {
        all = bhippi_vehicle::skins::NAMES.iter().map(|n| (*n).to_string()).collect();
    }
    let all = std::sync::Mutex::new(all.into_iter());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some(one) = all.lock().ok().and_then(|mut a| a.next()) else { return };
                    let (name, rest) = one.split_once('=').unwrap_or((&one, "#b8a58c"));
                    let mut rest = rest.split(',');
                    let a = rest.next().unwrap_or("#b8a58c");
                    let b = rest.next().unwrap_or("");
                    let across = rest.next().and_then(|m| m.parse().ok()).unwrap_or(2.0);
                    match bhippi_vehicle::skins::sample(name, a, b, across, 640) {
                        Ok(png) => {
                            if let Err(e) = std::fs::write(out.join(format!("{name}.png")), png) {
                                eprintln!("{name}: {e}");
                            }
                        }
                        Err(e) => eprintln!("{name}: {e}"),
                    }
                }
            });
        }
    });
    Ok(())
}
