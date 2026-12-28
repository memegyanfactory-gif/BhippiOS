//! Encoders: who can pack pictures on this PC, which settings are tried one
//! after the other, and what they give, cut into pieces.
//!
//! A chip packs several films in the time one plays, but every maker's
//! refuses something else. So there is always a next way: the chip with
//! nothing but the necessary said to it, the chip as if there were 30
//! pictures a second, and then Windows' own encoder in the same three steps.

#[cfg(windows)]
mod mf;

use std::collections::VecDeque;

use bhippi_video::time::Rate;
use serde::{Deserialize, Serialize};

use super::mp4::One;
use super::nv12::Ready;
use super::stream::{Codec, Sets, Truth, apart, facts, is_full, right};

/// Below this encoders refuse a picture, chips and Windows' own one. A
/// smaller film gets an edge that nobody sees.
const LEAST: [u32; 2] = [160, 48];
/// The rate every encoder takes.
const SLOW: u32 = 30;

/// Who packs, and with which settings.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Way {
    pub codec: Codec,
    /// The name of the encoder.
    pub by: String,
    pub chip: bool,
    pub care: Care,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Care {
    /// Everything as it should be.
    Full,
    /// Nothing but size, rate and bits: some refuse more.
    Plain,
    /// As if there were 30 pictures a second, with fewer bits for each
    /// second: some refuse faster ones. The file knows how fast it is.
    Slow,
}

/// An encoder of this PC.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Encoder {
    pub codec: Codec,
    pub name: String,
    pub chip: bool,
}

/// All of them, the chips first.
pub fn encoders() -> Vec<Encoder> {
    #[cfg(windows)]
    return mf::encoders();
    #[cfg(not(windows))]
    Vec::new()
}

/// Everything that is tried for a film, in this order.
pub fn ways(all: &[Encoder], codec: Codec, chip: bool, rate: Rate) -> Vec<Way> {
    let mine = all.iter().filter(|e| e.codec == codec && (chip || !e.chip));
    let mut ways = Vec::new();
    for e in mine {
        let slow = rate.parts() != (SLOW, 1);
        for care in [Care::Full, Care::Plain, Care::Slow] {
            if care != Care::Slow || slow {
                ways.push(Way { codec, by: e.name.clone(), chip: e.chip, care });
            }
        }
    }
    // A chip's last resort is still quicker than all of the processor.
    ways.sort_by_key(|w| !w.chip);
    ways
}

/// What is asked of an encoder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wish {
    /// The film's own size.
    pub size: [u32; 2],
    pub rate: Rate,
    /// Bits a second.
    pub bits: u32,
}

/// The size a picture must have for this encoder.
pub fn whole(way: &Way, size: [u32; 2]) -> [u32; 2] {
    size.map(|n| n.max(LEAST[usize::from(!way.chip)]))
}

/// What came out of an encoder for one picture.
pub struct Packet {
    /// When it is seen, as it was said when it went in. Only good for
    /// comparing: some encoders move all of them.
    at: i64,
    data: Vec<u8>,
}

/// An encoder at work.
trait Coder: Send {
    /// Takes the next picture, sooner or later. `full`: nothing before it may
    /// be needed for it or for what follows.
    fn give(&mut self, picture: Ready, full: bool) -> Result<(), String>;
    /// No more pictures: everything that is left comes out.
    fn end(&mut self) -> Result<(), String>;
    /// What came out since the last time.
    fn take(&mut self) -> Vec<Packet>;
    /// What it said about the whole stream, for those that say it only once.
    fn sets(&self) -> Vec<u8>;
}

/// Pictures that belong together, packed. The first one is full.
#[derive(Debug, Clone, PartialEq)]
pub struct Packed {
    pub sets: Sets,
    /// Counted from the first one of these.
    pub all: Vec<One>,
    pub data: Vec<u8>,
}

/// Packs pieces, one after the other.
pub struct Packer {
    coder: Box<dyn Coder>,
    truth: Truth,
    codec: Codec,
    /// How many pictures each piece has that went in.
    wanted: VecDeque<usize>,
    came: VecDeque<Packet>,
    done: Vec<Packed>,
    sets: Sets,
}

impl Packer {
    /// None of the settings is wrong by itself: another way may do.
    pub fn new(way: &Way, wish: &Wish) -> Result<Self, String> {
        #[cfg(windows)]
        let coder: Box<dyn Coder> = Box::new(mf::Encoder::new(way, wish)?);
        #[cfg(not(windows))]
        let coder: Box<dyn Coder> = Err(format!("There is no {} here.", way.by))?;
        let (num, den) = wish.rate.parts();
        let truth = Truth { size: wish.size, rate: [num, den], bits: wish.bits };
        Ok(Self::of(coder, way.codec, truth))
    }

    fn of(coder: Box<dyn Coder>, codec: Codec, truth: Truth) -> Self {
        let (wanted, came) = (VecDeque::new(), VecDeque::new());
        Self { coder, truth, codec, wanted, came, done: Vec::new(), sets: Sets::new() }
    }

    /// The next picture. `first`: of a piece with so many pictures.
    pub fn give(&mut self, picture: Ready, first: Option<usize>) -> Result<(), String> {
        self.wanted.extend(first);
        self.coder.give(picture, first.is_some())?;
        self.sort()
    }

    pub fn end(&mut self) -> Result<(), String> {
        self.coder.end()?;
        self.sort()?;
        if !self.wanted.is_empty() || !self.came.is_empty() {
            return Err("Some pictures did not come back.".into());
        }
        Ok(())
    }

    /// The pieces that are ready.
    pub fn take(&mut self) -> Vec<Packed> {
        std::mem::take(&mut self.done)
    }

    fn sort(&mut self) -> Result<(), String> {
        self.came.extend(self.coder.take());
        while let Some(n) = self.wanted.front().copied().filter(|n| self.came.len() >= *n) {
            self.wanted.pop_front();
            let all: Vec<Packet> = self.came.drain(..n).collect();
            let piece = self.piece(all)?;
            self.done.push(piece);
        }
        Ok(())
    }

    fn piece(&mut self, all: Vec<Packet>) -> Result<Packed, String> {
        // Some are packed before others that are seen earlier.
        let mut order: Vec<usize> = (0..all.len()).collect();
        order.sort_by_key(|i| all[*i].at);
        let mut ones = vec![One { bytes: 0, full: false, shown: 0 }; all.len()];
        order.iter().zip(0..).for_each(|(i, shown)| ones[*i].shown = shown);
        let mut data = Vec::with_capacity(all.iter().map(|p| p.data.len()).sum());
        for (i, p) in all.iter().enumerate() {
            let (sets, picture) =
                apart(self.codec, &p.data).ok_or("It gave something that is no picture.")?;
            if i == 0 {
                self.know(sets)?;
            }
            // Only the first one is needed for that: others may well be full.
            ones[i].full = i == 0 && is_full(self.codec, &picture);
            ones[i].bytes = picture.len() as u32;
            data.extend(picture);
        }
        if !ones[0].full || ones[0].shown != 0 {
            return Err("A piece does not begin with a full picture.".into());
        }
        Ok(Packed { sets: self.sets.clone(), all: ones, data })
    }

    /// The facts about the stream: with every full picture, or only once.
    fn know(&mut self, mut sets: Sets) -> Result<(), String> {
        if sets.is_empty() && self.sets.is_empty() {
            sets = facts(self.codec, &self.coder.sets());
        }
        if !sets.is_empty() {
            let odd = "It says something unusual about its stream.";
            self.sets = right(self.codec, &sets, &self.truth).ok_or(odd)?;
        }
        let none = "It says nothing about its stream.";
        if self.sets.is_empty() { Err(none.into()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::nv12::Nv12;
    use super::*;

    fn encoder(codec: Codec, name: &str, chip: bool) -> Encoder {
        Encoder { codec, name: name.into(), chip }
    }

    #[test]
    fn there_is_always_a_next_way() {
        let all = [
            encoder(Codec::H264, "soft", false),
            encoder(Codec::H264, "chip", true),
            encoder(Codec::Hevc, "chip", true),
        ];
        let say = |codec, chip, rate| -> Vec<String> {
            let ways = ways(&all, codec, chip, rate);
            ways.iter().map(|w| format!("{} {:?}", w.by, w.care)).collect()
        };
        let fast = Rate::new(60, 1).unwrap();
        assert_eq!(
            say(Codec::H264, true, fast),
            ["chip Full", "chip Plain", "chip Slow", "soft Full", "soft Plain", "soft Slow"]
        );
        assert_eq!(say(Codec::H264, false, Rate::USUAL), ["soft Full", "soft Plain"]);
        assert_eq!(say(Codec::Hevc, true, Rate::USUAL).len(), 2);
        assert!(say(Codec::Hevc, false, fast).is_empty());
        assert!(say(Codec::Av1, true, fast).is_empty());
    }

    /// Gives what it gets, the second and third in the other order.
    struct Fake(Vec<Packet>, i64);

    impl Coder for Fake {
        fn give(&mut self, _: Ready, full: bool) -> Result<(), String> {
            let kind = if full { 0x65 } else { 0x41 };
            let mut data = vec![0, 0, 0, 1, kind, self.1 as u8 + 1];
            if full {
                let sets = super::super::stream::tests::sets(&[
                    "67640028ac2b403c0113f2e02d4040405000003e80000ea600f1c2aa",
                    "68ee3cb0",
                ]);
                let sets: Vec<u8> =
                    sets.iter().flat_map(|s| [&[0, 0, 1], &s[..]].concat()).collect();
                data.splice(0..0, sets);
            }
            self.0.push(Packet { at: self.1 * 100 + 7, data });
            self.1 += 1;
            let n = self.0.len();
            if self.1 % 3 == 0 {
                self.0.swap(n - 1, n - 2);
            }
            Ok(())
        }

        fn end(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn take(&mut self) -> Vec<Packet> {
            if self.1 % 3 == 2 { Vec::new() } else { std::mem::take(&mut self.0) }
        }

        fn sets(&self) -> Vec<u8> {
            Vec::new()
        }
    }

    #[test]
    fn pieces_know_which_picture_is_which() {
        let truth = Truth { size: [1920, 1080], rate: [30, 1], bits: 1_000_000 };
        let mut p = Packer::of(Box::new(Fake(Vec::new(), 0)), Codec::H264, truth);
        let picture = || Ready::Here(Arc::new(Nv12 { size: [2, 2], all: Vec::new() }));
        for i in 0..9 {
            p.give(
                picture(),
                match i {
                    0 => Some(6),
                    6 => Some(3),
                    _ => None,
                },
            )
            .unwrap();
        }
        p.end().unwrap();
        let all = p.take();
        assert_eq!(all.len(), 2);
        let shown = |p: &Packed| p.all.iter().map(|o| o.shown).collect::<Vec<_>>();
        assert_eq!((shown(&all[0]), shown(&all[1])), (vec![0, 2, 1, 3, 5, 4], vec![0, 2, 1]));
        assert_eq!(all[0].data[..12], [0, 0, 0, 2, 0x65, 1, 0, 0, 0, 2, 0x41, 3]);
        assert_eq!(all[1].data[..6], [0, 0, 0, 2, 0x65, 7]);
        assert!(all[0].all[0].full && !all[0].all[1].full);
        // A piece in the middle of others does not begin by itself.
        p.wanted.push_back(1);
        p.came.push_back(Packet { at: 0, data: vec![0, 0, 1, 0x41, 9] });
        assert!(p.sort().is_err());
    }
}
