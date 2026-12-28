//! What is in these films: `study <copies folder> <file>…`.

use std::path::Path;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let copies = args.next().unwrap_or_default();
    for file in args {
        let begun = Instant::now();
        match bhippi_film::study::study(Path::new(&file), Path::new(&copies), 0.0, &|| false) {
            Ok((s, _)) => {
                let name = Path::new(&file).file_name().unwrap_or_default().to_string_lossy();
                println!("{name}: {:.2} s, {:?}, took {:.2?}", s.to, s.facts.size, begun.elapsed());
                for s in &s.shots {
                    println!(
                        "  {:6.2}-{:6.2}  best {:.2}-{:.2} {:.2}  moves {:.3}  camera {:+.3} {:+.3} x{:.3}  \
                         shake {:.4}  light {:.2}  sharp {:.2}  warm {:+.2}",
                        s.from,
                        s.to,
                        s.best[0],
                        s.best[1],
                        s.good,
                        s.moves,
                        s.camera[0],
                        s.camera[1],
                        s.camera[2],
                        s.shake,
                        s.light,
                        s.sharp,
                        s.warm
                    );
                }
            }
            Err(e) => println!("{file}: {} {}", e.message, e.fix),
        }
    }
}
