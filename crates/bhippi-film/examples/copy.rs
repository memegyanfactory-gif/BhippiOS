//! Makes editing copies of the given files and says how long everything took
//! (video plan VE0.2): `cargo run -p bhippi-film --example copy -- <folder> <files…>`.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use bhippi_film::copy::{self, Cache, Strip, Tape, Waves, Wish};
use bhippi_film::ticks;

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("a folder for the copies");
    let threads = std::env::var("THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(3);
    let cache = Cache::new(folder, 20 << 30);
    for path in args {
        let path = Path::new(&path);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let to = cache.entry(path).expect("readable");
        let wish = Wish { threads, say: &|_| {}, stop: &AtomicBool::new(false) };
        let t = Instant::now();
        let facts = match copy::pictures(path, &to, &wish) {
            Ok(f) => f,
            Err(e) => {
                println!("{name}: {e:?}");
                continue;
            }
        };
        let (made, long) = (ms(t), ticks::seconds(facts.end));
        let t = Instant::now();
        let sound = copy::sound(path, &to, &wish);
        let heard = ms(t);
        let copy = Strip::open(&to.pictures()).expect("just made");
        let size = std::fs::metadata(to.pictures()).map_or(0, |m| m.len());
        // Every picture in order, then anywhere; ready to be painted.
        let n = copy.count();
        let mut shown = vec![0.0; 0];
        let all = Instant::now();
        for i in 0..n.min(400) {
            copy.picture(i).expect("there");
        }
        let each = ms(all) / n.min(400) as f64;
        for i in 0..200 {
            let t = Instant::now();
            let p = copy.picture(i * 7919 % n).expect("there");
            p.small(copy.size);
            shown.push(ms(t));
        }
        shown.sort_by(f64::total_cmp);
        println!(
            "{name}: {:?} {} {:.0}/s {long:.1} s by {:?}\n  copy {:?}: {n} pictures in {:.0} ms, {:.1}x, {:.1} ms each, {:.1} kB each\n  read {each:.2} ms, read and painted {:.2} ms, slowest {:.2}",
            facts.size,
            facts.codec,
            facts.rate,
            facts.by,
            copy.size,
            made,
            long * 1000.0 / made,
            made / n as f64,
            size as f64 / n as f64 / 1000.0,
            shown[100],
            shown[199],
        );
        match sound {
            Ok(samples) => {
                let (tape, t) = (Tape::open(&to.sound()).expect("made"), Instant::now());
                let mut some = vec![[0.0; 2]; 4_800];
                (0..100).for_each(|i| tape.read(i * 7_919 % samples as i64, &mut some));
                let read = ms(t) / 100.0;
                let (w, t) = (Waves::open(&to.waves()).expect("made"), Instant::now());
                let step = samples as f64 / 2_000.0;
                let high = (0..2_000).map(|i| w.between(i as f64 * step, (i + 1) as f64 * step)[1]);
                let high = high.fold(0.0, f32::max);
                println!(
                    "  sound: {:.1} s in {heard:.0} ms, {:.0}x; a tenth of a second {read:.3} ms; 2,000 columns of its wave {:.2} ms (highest {high:.2})",
                    samples as f64 / 48_000.0,
                    samples as f64 / 48.0 / heard,
                    ms(t),
                );
            }
            Err(e) => println!("  sound: {}", e.message),
        }
    }
}
