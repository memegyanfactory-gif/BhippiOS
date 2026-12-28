//! Draws moments of a video into picture files, to look at.
//!
//! `look <out.png> <WxH> <seconds,…> <commands or file with commands> [card]`
//! With `card` the graphics card draws.
//! Sources are files beside the commands; the first picture of each is shown. Several moments stand
//! side by side in rows of three.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use bhippi_film::draw::{Painter, Pictures, Sheet};
use bhippi_film::picture::Planes;
use bhippi_video::commands::{World, run};
use bhippi_video::doc::{Facts, Source, Video};
use bhippi_video::seen::{Eye, Files};
use bhippi_video::time::Rate;

struct Here(PathBuf);

impl World for Here {
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let film = bhippi_film::reader::look(&self.0.join(path)).map_err(|e| e.message)?;
        let still = film.kind == bhippi_film::reader::Kind::Still;
        let seconds = (!still).then(|| bhippi_film::ticks::seconds(film.end));
        Ok((path.into(), Facts { seconds, picture: Some(film.size), sound: film.sound.is_some() }))
    }
}

struct Stills(PathBuf, HashMap<String, Option<Arc<Planes>>>);

impl Pictures for Stills {
    fn picture(&mut self, s: &Arc<Source>, _: f64, _: [f64; 2]) -> Option<Arc<Planes>> {
        let path = self.0.join(s.origin.path());
        let read = || {
            let mut film = bhippi_film::reader::Film::open(&path).ok()?;
            let (_, picture) = film.at(0).ok()??;
            let size = film.facts.size;
            Some(Arc::new(picture.planes(size)))
        };
        self.1.entry(s.id.to_string()).or_insert_with(read).clone()
    }
}

struct Solid;
impl Files for Solid {
    fn is_solid(&self, s: &Source) -> bool {
        !s.origin.path().contains("logo")
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, size, moments, commands, more @ ..] = &args[..] else {
        return println!("look <out.png> <WxH> <seconds,...> <commands or their file> [card]");
    };
    let size: Vec<u32> = size.split('x').filter_map(|n| n.parse().ok()).collect();
    let size = [size[0], size[1]];
    let (text, here) = match std::fs::read_to_string(commands) {
        Ok(t) => (t, Path::new(commands).parent().unwrap_or(Path::new(".")).to_path_buf()),
        Err(_) => (commands.clone(), PathBuf::from(".")),
    };
    let video = Arc::new(Video::new("look", size, Rate::USUAL));
    let video = match run(&video, &Here(here.clone()), &text) {
        Ok(done) => done.video,
        Err(e) => return println!("{e}"),
    };
    let moments: Vec<f64> = moments.split(',').filter_map(|m| m.trim().parse().ok()).collect();
    let (mut painter, mut files) = (Painter::default(), Stills(here, HashMap::new()));
    let columns = moments.len().min(3) as u32;
    let rows = (moments.len() as u32).div_ceil(3);
    let mut all = image::RgbaImage::new(size[0] * columns, size[1] * rows);
    let eye = Eye::new(video.clone());
    #[cfg(windows)]
    let mut card = more
        .contains(&"card".to_string())
        .then(|| bhippi_film::draw::card::Easel::open().map(Arc::new).expect("a graphics card"));
    #[cfg(not(windows))]
    let _ = more;
    for (i, at) in moments.iter().enumerate() {
        let seen = eye.seen(None, at * video.rate.per_second(), &Solid);
        painter.draw(&video, &seen, size, &mut files);
        let mut time = |painter: &mut Painter| -> (Sheet, f64) {
            let from = Instant::now();
            let sheet = painter.draw(&video, &seen, size, &mut files);
            (sheet, from.elapsed().as_secs_f64() * 1e3)
        };
        // The files are open. Now all of it once more, and once as it is
        // when nothing has changed.
        let (_, new) = time(&mut Painter::default());
        let (sheet, again) = time(&mut painter);
        println!("{at} s: {new:.2} ms, again {again:.2} ms, {} missing", painter.missing());
        #[cfg(windows)]
        let sheet = match &mut card {
            Some(easel) => on_card(easel, &video, &seen, size, &mut files),
            None => sheet,
        };
        let (left, top) = (i as u32 % 3 * size[0], i as u32 / 3 * size[1]);
        for (n, p) in sheet.bgra.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (n as u32 % size[0], n as u32 / size[0]);
            all.put_pixel(left + x, top + y, image::Rgba([p[2], p[1], p[0], 255]));
        }
    }
    if let Err(e) = all.save(out) {
        println!("{out}: {e}");
    }
}

/// The same by the graphics card, and how long that takes: one picture from
/// the first word to its last pixel, and how many there are in a second when
/// they follow each other.
#[cfg(windows)]
fn on_card(
    easel: &Arc<bhippi_film::draw::card::Easel>,
    video: &Video,
    seen: &bhippi_video::seen::Seen,
    size: [u32; 2],
    files: &mut Stills,
) -> Sheet {
    let mut painter = bhippi_film::draw::card::Painter::new(easel.clone());
    let mut draw = |files: &mut Stills| painter.draw(video, seen, size, files).expect("the card");
    let from = Instant::now();
    drop(draw(files).sheet());
    let first = from.elapsed().as_secs_f64() * 1e3;
    let from = Instant::now();
    let there = draw(files);
    let told = from.elapsed().as_secs_f64() * 1e3;
    let sheet = there.sheet().expect("a picture");
    let one = from.elapsed().as_secs_f64() * 1e3;
    let (from, many) = (Instant::now(), 40);
    let mut way = std::collections::VecDeque::new();
    for _ in 0..many {
        way.push_back(draw(files));
        if way.len() > 3 {
            drop(way.pop_front().map(|p| p.sheet()));
        }
    }
    way.into_iter().for_each(|p| drop(p.sheet()));
    let each = from.elapsed().as_secs_f64() * 1e3 / f64::from(many);
    println!(
        "  card: first {first:.2} ms, then {one:.2} ms ({told:.2} to say it), {each:.2} ms each in a row"
    );
    sheet
}
