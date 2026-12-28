//! What can be made on this PC. Every encoder is tried once with a few
//! pictures, and the answer is written down: so only what works is offered,
//! and one that takes the whole process down does so once.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::Format;
use super::check::{self, Opened, Wanted};
use super::coder::{Encoder, Way, Wish, encoders, ways, whole};
use super::film::{Film, join};
use super::known::Known;
use super::names::put;
use super::nv12::{Nv12, Ready};
use super::other;
use super::pieces::{Key, Pieces};
use super::reads::Reads;
use super::stop::Stop;
use crate::draw::Sheet;
use crate::reader::{self, By};

/// Counted up when encoders are used in another way.
const VERSION: u32 = 2;
const NOTE: &str = "encoders.json";
/// The trial: a size and a rate every encoder takes, in two pieces.
const SIZE: [u32; 2] = [640, 360];
const COUNT: u32 = 12;

/// A kind of file this PC can make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub format: Format,
    /// By the encoder chip.
    pub chip: bool,
    /// Without it too.
    pub plain: bool,
    /// Windows' own programs can play it here. If not, other PCs and phones
    /// may still do.
    pub plays: bool,
}

/// What came of trying an encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Trial {
    /// Written down before it is tried. Who finds this later knows that it
    /// did not end well.
    Begun,
    Broken,
    Works {
        plays: bool,
    },
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Note {
    version: u32,
    tried: Vec<(Encoder, Trial)>,
    offers: Vec<Offer>,
}

impl Note {
    fn read(folder: &Path) -> Option<Self> {
        let text = fs::read(folder.join(NOTE)).ok()?;
        serde_json::from_slice(&text).ok().filter(|n: &Self| n.version == VERSION)
    }

    fn write(&self, folder: &Path) {
        // Without it everything is tried once more the next time.
        let part = folder.join(format!("{NOTE}.{}.part", std::process::id()));
        let text = serde_json::to_vec_pretty(self).unwrap_or_default();
        let _ = fs::create_dir_all(folder)
            .and_then(|()| fs::write(&part, text))
            .and_then(|()| put(&part, &folder.join(NOTE)));
    }
}

/// What was found the last time, without looking again. `folder` is where
/// the answer is kept: one for all projects.
pub fn known(folder: &Path) -> Option<Vec<Offer>> {
    Note::read(folder).map(|n| n.offers).filter(|o| !o.is_empty())
}

/// Everything that can be made here. The first time this takes a few
/// seconds, and then only when there is a new encoder.
pub fn offers(folder: &Path) -> Vec<Offer> {
    let try_out = |e: &Encoder| {
        // The trial of a chip is as short as everything else a chip does.
        let ways = ways(std::slice::from_ref(e), e.codec, true, Rate::USUAL);
        ways.iter().find_map(|way| trial(way, folder).ok())
    };
    found(folder, &encoders(), &try_out, &other::kinds().unwrap_or_default())
}

fn found(
    folder: &Path,
    encoders: &[Encoder],
    try_out: &dyn Fn(&Encoder) -> Option<bool>,
    others: &[Format],
) -> Vec<Offer> {
    let mut note = Note::read(folder).unwrap_or_default();
    note.version = VERSION;
    note.tried.retain(|(e, _)| encoders.contains(e));
    for (_, trial) in note.tried.iter_mut().filter(|t| t.1 == Trial::Begun) {
        *trial = Trial::Broken;
    }
    for e in encoders {
        if note.tried.iter().any(|t| t.0 == *e) {
            continue;
        }
        note.tried.push((e.clone(), Trial::Begun));
        note.write(folder);
        let trial = try_out(e).map_or(Trial::Broken, |plays| Trial::Works { plays });
        note.tried.last_mut().into_iter().for_each(|t| t.1 = trial);
        note.write(folder);
    }
    let offers = offered(&note.tried, others);
    if note.offers != offers {
        note.offers.clone_from(&offers);
        note.write(folder);
    }
    offers
}

fn offered(tried: &[(Encoder, Trial)], others: &[Format]) -> Vec<Offer> {
    let of = |format: Format| {
        // Without FFmpeg there is nobody to put it into another kind of file.
        let codec = format.codec().filter(|_| format.case().is_none() || !others.is_empty());
        let works = |chip: bool| {
            let mine = tried.iter().filter(|(e, _)| Some(e.codec) == codec && e.chip == chip);
            mine.filter_map(
                |(_, t)| if let Trial::Works { plays } = t { Some(*plays) } else { None },
            )
            .reduce(|a, b| a || b)
        };
        let (chip, plain) = (works(true), works(false));
        let other = others.contains(&format);
        let own = [Format::Gif, Format::Wav, Format::Wav16].contains(&format)
            || format.is_folder()
            || (format == Format::M4a && cfg!(windows));
        let plays = match format {
            // Windows shows none of these.
            Format::ProRes | Format::Dnxhr | Format::Lossless | Format::Flv => false,
            _ if codec.is_some() => chip == Some(true) || plain == Some(true) || other,
            _ => true,
        };
        let plain = own || other || plain.is_some();
        (plain || chip.is_some()).then_some(Offer { format, chip: chip.is_some(), plain, plays })
    };
    Format::ALL.into_iter().filter_map(of).collect()
}

/// Makes a small film as in a real export, and looks at it. Says whether
/// Windows can play it here.
fn trial(way: &Way, folder: &Path) -> Result<bool, Stop> {
    let place = Place(folder.join(format!("trial.{}", std::process::id())));
    let pieces = Arc::new(Pieces::new(&place.0));
    let known = Known::new(&place.0, &place.0, pieces.clone(), Reads::new(|_| {}));
    let wish = Wish { size: SIZE, rate: Rate::USUAL, bits: 3_000_000 };
    let cut = [0, COUNT / 2].map(|n| (n..n + COUNT / 2, Key::of(&n)));
    let mut film = Film::new(way.clone(), wish, &cut, &pieces);
    let mut next = 0..COUNT;
    film.pack(&known, &pieces, || {
        next.next().map(|n| Ready::Here(Arc::new(Nv12::of(&picture(n), whole(way, SIZE)))))
    })?;
    let to = place.0.join("trial.mp4");
    join(Some(&film), None, None, &pieces, &to)?;
    let some = film.some(1);
    let wanted = Wanted { size: SIZE, rate: wish.rate, pictures: COUNT, some, sound: None };
    check::lists(&to, &wanted)?;
    Opened::new(&to, &wanted, true)?.look(&wanted)?;
    Ok(reader::Film::open_by(&to, By::Windows).is_ok())
}

/// Something that moves.
fn picture(n: u32) -> Sheet {
    let mut s = Sheet::raw(SIZE, false);
    for (i, p) in s.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % SIZE[0], i as u32 / SIZE[0]);
        let on = ((x + n * 24) / 80 + y / 60).is_multiple_of(2);
        *p = [if on { 210 } else { 40 }, (x * 255 / SIZE[0]) as u8, (n * 20) as u8, 255];
    }
    s
}

/// A folder that goes with this.
struct Place(PathBuf);

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::export::stream::Codec;

    fn folder(name: &str) -> PathBuf {
        let all = std::env::temp_dir().join(format!("bhippi-can-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&all);
        all
    }

    fn encoder(codec: Codec, name: &str, chip: bool) -> Encoder {
        Encoder { codec, name: name.into(), chip }
    }

    #[test]
    fn every_encoder_is_tried_once_and_only_what_works_is_offered() {
        let here = folder("once");
        let mut all = vec![
            encoder(Codec::H264, "chip", true),
            encoder(Codec::H264, "soft", false),
            encoder(Codec::Hevc, "chip", true),
            encoder(Codec::Av1, "chip", true),
        ];
        let tried = RefCell::new(Vec::new());
        let try_out = |e: &Encoder| {
            tried.borrow_mut().push(format!("{:?}", e.codec));
            match e.codec {
                Codec::H264 => Some(true),
                Codec::Hevc => Some(false),
                Codec::Av1 => None,
            }
        };
        assert_eq!(known(&here), None);
        let offers = found(&here, &all, &try_out, &[Format::Webm]);
        let say = |f: Format| {
            let o = offers.iter().find(|o| o.format == f)?;
            Some((o.chip, o.plain, o.plays))
        };
        assert_eq!(say(Format::H264), Some((true, true, true)));
        assert_eq!(say(Format::Hevc), Some((true, false, false)));
        assert_eq!((say(Format::Av1), say(Format::ProRes)), (None, None));
        assert_eq!(say(Format::Webm), Some((false, true, true)));
        assert_eq!(say(Format::Gif), Some((false, true, true)));
        assert_eq!(known(&here).as_ref(), Some(&offers));
        assert_eq!(found(&here, &all, &try_out, &[Format::Webm]), offers);
        assert_eq!(tried.borrow().len(), 4, "none of them again");
        // Only what is new is tried, and what is gone is not offered.
        all.remove(2);
        all.push(encoder(Codec::Av1, "new", true));
        let offers = found(&here, &all, &try_out, &[]);
        assert_eq!(tried.borrow().len(), 5);
        assert!(!offers.iter().any(|o| matches!(o.format, Format::Hevc | Format::Webm)));
        fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn one_that_takes_everything_down_is_not_tried_again() {
        let here = folder("down");
        let all = [encoder(Codec::H264, "bad", true), encoder(Codec::H264, "good", false)];
        let falls = std::panic::catch_unwind(|| {
            let fall = |_: &Encoder| -> Option<bool> { std::panic::resume_unwind(Box::new(())) };
            found(&here, &all, &fall, &[])
        });
        assert!(falls.is_err());
        let try_out = |e: &Encoder| {
            assert_eq!(e.name, "good");
            Some(true)
        };
        let offers = found(&here, &all, &try_out, &[]);
        let film = offers.iter().find(|o| o.format == Format::H264).unwrap();
        assert_eq!((film.chip, film.plain), (false, true));
        // A note nobody can read is written anew.
        fs::write(here.join(NOTE), "half of").unwrap();
        assert_eq!(found(&here, &all[1..], &try_out, &[]), offers);
        fs::remove_dir_all(here).unwrap();
    }

    #[test]
    fn what_this_pc_offers_works() {
        let here = folder("real");
        let offers = offers(&here);
        println!("{offers:?}");
        for f in [Format::Gif, Format::Png, Format::Wav] {
            assert!(offers.iter().any(|o| o.format == f && o.plain));
        }
        if cfg!(windows) {
            let film = offers.iter().find(|o| o.format == Format::H264).unwrap();
            assert!(film.plain && film.plays, "{film:?}");
        }
        let left: Vec<_> = fs::read_dir(&here).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, [NOTE], "nothing else is left");
        fs::remove_dir_all(here).unwrap();
    }
}
