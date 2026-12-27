//! How long each part of making and showing a small picture takes, on one
//! thread: `cargo run -p bhippi-film --example parts -- <files…>`.

use std::path::Path;
use std::time::Instant;

use bhippi_film::jpeg::{self, Plane, Writer};
use bhippi_film::picture::{fitted, half};
use bhippi_film::reader::Film;

fn main() {
    for path in std::env::args().skip(1) {
        let mut film = Film::open(Path::new(&path)).expect("a film");
        let size = fitted(film.facts.size, 960);
        let writer = Writer::new(85);
        let mut all = [const { Vec::new() }; 7];
        film.rewind().expect("from the start");
        for _ in 0..60 {
            let t = Instant::now();
            let Ok(Some((_, p))) = film.step() else { break };
            let mut took = vec![t.elapsed()];
            let mut time = |f: &mut dyn FnMut()| {
                let t = Instant::now();
                f();
                took.push(t.elapsed());
            };
            let mut planes = None;
            time(&mut || planes = Some(p.planes(size)));
            let s = planes.expect("made");
            let mut packed = Vec::new();
            time(&mut || {
                let small = half(s.size);
                let plane = |all, size| Plane { size, all };
                let (y, u, v) = (plane(&s.y, s.size), plane(&s.u, small), plane(&s.v, small));
                writer.colour(y, u, v, &mut packed);
            });
            time(&mut || drop(jpeg::read(&packed)));
            time(&mut || drop(s.small(size)));
            time(&mut || drop(s.small([640, 360])));
            time(&mut || drop(p.small(size)));
            for (all, t) in all.iter_mut().zip(took) {
                all.push(t.as_secs_f64() * 1000.0);
            }
        }
        print!("{path}: {:?}", film.facts.size);
        let names = ["next", "planes", "write", "read", "paint", "paint smaller", "small"];
        for (name, all) in names.iter().zip(&mut all) {
            all.sort_by(f64::total_cmp);
            print!("  {name} {:.2}", all[all.len() / 2]);
        }
        println!(" ms");
    }
}
