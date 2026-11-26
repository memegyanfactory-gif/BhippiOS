//! Loads every pet folder under a directory the way the app does and lists
//! problems, missing animations and how each effect is played:
//! `cargo run -p bhippi-pets --example check_pets -- crates/bhippi-pets/assets/pets`.

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| "crates/bhippi-pets/assets/pets".into());
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .expect("pets folder")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("pet.json").is_file())
        .collect();
    dirs.sort();
    let mut bad = 0;
    for dir in dirs {
        match bhippi_pets::Pet::load(&dir) {
            Ok(pet) => {
                let m = &pet.manifest;
                println!(
                    "{} ({}, {}, {}x{}): {} animations, signature {:?}",
                    m.id,
                    m.name,
                    m.personality.as_str(),
                    m.size[0],
                    m.size[1],
                    m.animations.len(),
                    m.signature
                );
                if !m.missing().is_empty() {
                    println!("  missing (falls back): {:?}", m.missing());
                }
                for p in &pet.problems {
                    bad += 1;
                    println!("  PROBLEM: {p}");
                }
                for (name, fx) in &pet.effects {
                    let with: Vec<_> = m
                        .animations
                        .keys()
                        .filter(|a| m.effects_for(a).iter().any(|(n, _)| n == name))
                        .collect();
                    println!("  effect {name}: {:?} with {with:?}", fx.kind);
                }
            }
            Err(err) => {
                bad += 1;
                println!("{}: FAILED: {err}", dir.display());
            }
        }
    }
    if bad > 0 {
        std::process::exit(1);
    }
}
