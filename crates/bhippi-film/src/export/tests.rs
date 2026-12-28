//! Whole exports of small films. Every picture of the test films says which
//! one it is, so what comes out says what went in.

mod again;
mod files;
mod process;
mod random;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_video::commands::{World, run};
use bhippi_video::doc::{Facts, Video};
use bhippi_video::time::Rate;

use super::{Done, Ended, File, Format, Gate, Order, Step, Tell, make};
use crate::reader::{self, Film, Kind};
use crate::sound::{self, RATE, Stereo};
use crate::talk::Trouble;
use crate::ticks;

/// The shape of the test films.
const SMALL: [u32; 2] = [96, 64];

/// A project with some of the test films in it: a test may damage them.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str, films: &[&str]) -> Self {
        let all = std::env::temp_dir().join(format!("bhippi-export-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&all);
        fs::create_dir_all(&all).unwrap();
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/films");
        for f in films {
            fs::copy(from.join(f), all.join(f)).unwrap();
        }
        Self(all)
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// What lies in a folder of it, by name.
    pub fn list(&self, name: &str) -> Vec<String> {
        let all = fs::read_dir(self.at(name)).into_iter().flatten().flatten();
        let mut all: Vec<String> =
            all.map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        all.sort_unstable();
        all
    }

    /// A video made by commands.
    #[track_caller]
    pub fn video(&self, size: [u32; 2], commands: &str) -> Arc<Video> {
        self.changed(&Arc::new(Video::new("t", size, Rate::USUAL)), commands)
    }

    #[track_caller]
    pub fn changed(&self, v: &Arc<Video>, commands: &str) -> Arc<Video> {
        run(v, self, commands).unwrap_or_else(|e| panic!("{e}")).video
    }

    /// Without the chip, which takes half a second to begin.
    pub fn order(&self, video: &Video, files: Vec<File>) -> Order {
        let mut order = Order::new(video, &self.0, &self.at("cache"), files);
        order.chip = false;
        order
    }

    pub fn export(&self, video: &Video, files: Vec<File>) -> Vec<Ended> {
        make(&self.order(video, files), &Gate::default(), 3, &quiet())
    }

    /// One file, which has to come out.
    #[track_caller]
    pub fn one(&self, video: &Video, file: File) -> Done {
        done(self.export(video, vec![file]).remove(0))
    }
}

impl World for Folder {
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let f = reader::look(&self.at(path)).map_err(|e| e.message)?;
        let seconds = (f.kind != Kind::Still).then(|| ticks::seconds(f.end));
        let sound = f.sound.is_some();
        let picture = (f.kind != Kind::Sound).then_some(f.size);
        Ok((path.into(), Facts { seconds, picture, sound }))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn quiet() -> Tell {
    Arc::new(|_: Step| {})
}

#[track_caller]
fn done(end: Ended) -> Done {
    end.unwrap_or_else(|e| panic!("{}: {} {}", e.code, e.message, e.fix))
}

#[track_caller]
fn wrong(end: Ended) -> Trouble {
    end.expect_err("this cannot come out")
}

/// All of a film, twice as long as the picture's number goes: `n` is where a
/// clip of all sixty pictures begins.
const ALL: &str = "source_add file=numbers.mp4 id=n\nclip_add source=n at=0 id=a";

/// The numbers in the pictures of a finished film, one after the other. Each
/// has to be there at its time.
#[track_caller]
fn numbers(path: &Path, rate: Rate) -> Vec<usize> {
    let mut film = Film::open(path).unwrap_or_else(|e| panic!("{e}"));
    let count = film.facts.pictures.expect("its lists are known");
    let mut one = |n: u32| {
        let at = ticks::begin(n.into(), rate);
        let (begun, picture) = film.at(at).unwrap().unwrap();
        assert!((begun - at).abs() < ticks::SECOND / 2_000, "picture {n} at {begun}, not {at}");
        let size = picture.upright();
        number(&picture.small(size).bgra, size)
    };
    (0..count).map(&mut one).collect()
}

/// Eight fields along the top edge: white is a 1, the lowest bit on the left.
fn number(bgra: &[u8], size: [u32; 2]) -> usize {
    let [w, h] = size.map(|n| n as usize);
    let light = |i: usize| bgra[(h / 8 * w + (i * 2 + 1) * w / 16) * 4 + 1];
    (0..8).filter(|i| light(*i) > 128).map(|i| 1 << i).sum()
}

fn heard(path: &Path) -> Vec<Stereo> {
    let mut all = Vec::new();
    sound::decode(path, |some, _| {
        all.extend_from_slice(some);
        true
    })
    .unwrap_or_else(|e| panic!("{e}"));
    all
}

/// The tones of a film are where those of the test film are, which are a
/// second apart.
#[track_caller]
fn same_tones(here: &Folder, all: &[Stereo]) {
    let (is, want) = (tones(all), tones(&heard(&here.at("numbers.mp4"))));
    assert!(want.len() == 2 && is.len() == 2, "{is:?} instead of {want:?}");
    let far = is.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(far < 0.001, "{is:?} instead of {want:?}");
}

/// Where sounds begin after a silence, in seconds.
fn tones(all: &[Stereo]) -> Vec<f64> {
    let (mut found, mut quiet) = (Vec::new(), usize::MAX);
    for (i, s) in all.iter().enumerate() {
        if s[0].abs() > 0.05 {
            if quiet > RATE as usize / 10 {
                found.push(i as f64 / f64::from(RATE));
            }
            quiet = 0;
        } else {
            quiet = quiet.saturating_add(1);
        }
    }
    found
}
