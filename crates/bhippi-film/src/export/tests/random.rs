//! Videos nobody thought of: what is exported is compared with what the
//! painter and the mixer say it has to be, picture by picture.

use super::*;
use crate::draw::Painter;
use crate::export::check::{Fields, Opened, Wanted};
use crate::export::hear::Part;
use crate::export::known::Known;
use crate::export::order::shaped;
use crate::export::pieces::Pieces;
use crate::export::reads::Reads;
use crate::stock::{Stock, Want};

/// The same numbers every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self, most: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
        (self.0 >> 33) % most.max(1)
    }

    fn between(&mut self, from: u64, to: u64) -> u64 {
        from + self.next(to - from)
    }

    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.next(all.len() as u64) as usize]
    }

    /// Once in so many times.
    fn once(&mut self, many: u64) -> bool {
        self.next(many) == 0
    }
}

const FILMS: [&str; 6] =
    ["numbers.mp4", "late.mp4", "uneven.mp4", "turned.mp4", "opus.mp4", "tv.mov"];

fn commands(d: &mut Dice) -> String {
    let mut all = String::new();
    let clips = d.between(2, 6);
    let (mut at, mut close) = (0, true);
    for i in 0..clips {
        let (length, from) = (d.between(5, 45), d.next(14));
        let film = d.of(&FILMS);
        all += &format!("clip_add source={film} at={at}f length={length}f from={from}f id=c{i}");
        if d.once(3) {
            all += &format!(" scale=[{}, 1.{}]", d.of(&["0.5", "1", "1.3"]), d.next(10));
        }
        if d.once(4) {
            all += &format!(" x=0.{} y=-0.{}", d.next(4), d.next(4));
        }
        if d.once(4) {
            all += &format!(" turn={}", d.between(1, 360));
        }
        if d.once(4) {
            all += &format!(" speed={}", d.of(&["0.5", "2", "1.25"]));
        }
        if d.once(4) {
            all +=
                d.of(&[" light=0.7", " glow=0.4", " saturation=-1", " blur=0.2", " opacity=0.6"]);
        }
        all += "\n";
        // Sometimes nothing is there for a while.
        let gap = if d.once(5) { d.between(1, 20) } else { 0 };
        close &= i > 0 || gap == 0;
        at += length + gap;
    }
    if close && d.once(2) {
        all += "transition_add dissolve between=[c0, c1] length=6f\n";
    }
    if d.once(2) {
        all += &format!("title_add \"Take {{n}}\" at={}f length=25f\n", d.next(20));
    }
    if d.once(2) {
        all += &format!("clip_add source=sound.m4a track=music at={}f volume=0.5\n", d.next(9));
    }
    if d.once(3) {
        all += "clip_add source=numbers.mp4 track=overlay at=3f length=20f scale=0.3 x=0.3 blend=add\n";
    }
    all
}

#[test]
fn ten_videos_nobody_thought_of() {
    let here = Folder::new("random", &[&FILMS[..], &["sound.m4a"]].concat());
    for seed in 0..10u64 {
        let mut d = Dice(seed * 7_919 + 3);
        for _ in 0..4 {
            d.next(2);
        }
        let text = commands(&mut d);
        let size = d.of(&[[96, 64], [128, 72], [72, 128], [100, 100]]);
        let video = here.video(size, &text);
        let own = d.of(&[size, [192, 128], [160, 90], [90, 160], [64, 64], [214, 120]]);
        let mut file = File::new(here.at(&format!("out/{seed}.mp4")), own, Format::H264);
        file.quality = crate::export::Quality::Best;
        file.rate = d.of(&[None, None, Some([24, 1]), Some([60, 1]), Some([30_000, 1_001])]);
        let end = video.main.end();
        if d.once(3) {
            file.part = Some([d.next(end as u64 / 2) as i64, end - d.next(end as u64 / 3) as i64]);
        }
        println!("{seed}: {own:?} {:?} {:?}\n{text}", file.rate, file.part);
        let made = here.one(&video, file.clone());
        same_pictures(&here, &video, &file, &made);
        same_sound(&here, &video, &file, &made);
    }
}

fn same_pictures(here: &Folder, video: &Arc<Video>, file: &File, made: &Done) {
    let eye = bhippi_video::seen::Eye::new(shaped(video, file));
    let stock = Stock::new(&here.0, None, &[], Box::new(|_| {}));
    let known = known(here);
    let mut painter = Painter::default();
    let rate = file.rated(video.rate);
    let from = file.part.map_or(0, |p| p[0]) as f64;
    let step = video.rate.per_second() / rate.per_second();
    let one = |n: u32| {
        let at = from + f64::from(n) * step;
        let at = if (at - at.round()).abs() < 1e-6 { at.round() } else { at };
        let seen = eye.seen(None, at, &*known);
        let mut files = stock.view(video.rate, Want::Own, true, &|| false);
        let sheet = painter.draw(eye.video(), &seen, file.size, &mut files);
        assert!(files.lost.is_none(), "{:?}", files.lost);
        (n, Fields::of_sheet(&sheet))
    };
    let some: Vec<(u32, Fields)> = (0..made.pictures).map(one).collect();
    let wanted = Wanted { size: file.size, rate, pictures: made.pictures, some, sound: None };
    Opened::new(&made.path, &wanted, false)
        .and_then(|f| f.look(&wanted))
        .unwrap_or_else(|e| panic!("{e}"));
}

fn known(here: &Folder) -> Arc<Known> {
    let cache = here.at("cache");
    let pieces = Arc::new(Pieces::new(&cache));
    Arc::new(Known::new(&here.0, &cache, pieces, Reads::new(|_| {})))
}

fn same_sound(here: &Folder, video: &Arc<Video>, file: &File, made: &Done) {
    let eye = Arc::new(bhippi_video::seen::Eye::new(video.clone()));
    let from = video.rate.seconds(file.part.map_or(0, |p| p[0])) * f64::from(RATE);
    let length = (made.seconds * f64::from(RATE)).round() as u64;
    let part = Part { eye, from: from.round() as i64, length };
    let (known, gate) = (known(here), Gate::default());
    let there = part.key(&known).unwrap().is_some();
    assert_eq!(table_sound(&made.path), there);
    if !there {
        return;
    }
    let (mut mixed, mut want) = (part.mixed(&known, &gate, None), Vec::new());
    while let Some(some) = mixed.next().unwrap() {
        want.extend(some);
    }
    let is = heard(&made.path);
    assert!(is.len() >= want.len() && is.len() < want.len() + 1_100, "{} {}", is.len(), want.len());
    // As loud at every moment, though packed.
    let loud = |all: &[Stereo]| {
        let sum: f32 = all.iter().map(|s| s[0] * s[0] + s[1] * s[1]).sum();
        (sum / all.len() as f32 / 2.0).sqrt()
    };
    for (i, (a, b)) in is.chunks(1_200).zip(want.chunks(1_200)).enumerate() {
        let (a, b) = (loud(a), loud(b));
        assert!((a - b).abs() < 0.05 + b * 0.35, "at {} ms: {a} instead of {b}", i * 25);
    }
}

fn table_sound(path: &Path) -> bool {
    crate::table::read(path).unwrap().unwrap().sound.is_some()
}
