//! The sound of a film, packed once for all files that need it. It is one
//! stream from beginning to end: cut into parts that are packed by
//! themselves it could click where they meet. Only what comes out is kept in
//! parts of about a minute, so a long film needs no more memory than a short
//! one.

use std::sync::Arc;

use bhippi_geom::CommandError;
use serde::{Deserialize, Serialize};

use super::aac::{Aac, SKIP};
use super::gate::Gate;
use super::hear::Part;
use super::known::Known;
use super::mp4;
use super::pieces::{Key, Pieces, sum};
use super::stop::{Stop, cannot, unwritten};
use crate::sound::RATE;

/// Counted up when packing changes.
const VERSION: u32 = 2;
/// So many packets are kept together: about a minute.
const PACKETS: usize = 60 * RATE as usize / mp4::PACKET as usize;

/// What is heard in a file: which part of the video, and how much louder.
#[derive(Clone)]
pub struct Voice {
    pub part: Part,
    pub louder: Option<f64>,
    pub key: Key,
}

/// All that is needed to make it.
pub struct Hands<'a> {
    pub known: &'a Arc<Known>,
    pub pieces: &'a Pieces,
    pub gate: &'a Gate,
}

impl Voice {
    /// `own` is the number of the part, `loudness` in LUFS.
    pub fn new(
        part: Part,
        own: Key,
        loudness: Option<f64>,
        h: &Hands,
    ) -> Result<Self, CommandError> {
        let Some(wanted) = loudness else { return Ok(Self { part, louder: None, key: own }) };
        // Finding that out takes as long as hearing it a few times.
        let key = Key::of(&("louder", VERSION, own, wanted.to_bits()));
        let louder = match h.pieces.about::<f64>(key) {
            Some(by) => by,
            None => {
                let by = part.gain(h.known, h.gate, wanted)?;
                h.known.same()?;
                // Without it the next export hears it all once more.
                let _ = h.pieces.put(key, &by, &[]);
                by
            }
        };
        let key = Key::of(&(key, louder.to_bits()));
        Ok(Self { part, louder: Some(louder), key })
    }

    /// Hands it on bit by bit, and how much of it that was so far.
    pub fn all(
        &self,
        h: &Hands,
        mut to: impl FnMut(&[[f32; 2]], f64) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let mut mixed = self.part.mixed(h.known, h.gate, self.louder);
        let mut n = 0;
        while let Some(some) = mixed.next()? {
            n += some.len();
            to(&some, n as f64 / self.part.length as f64)?;
        }
        Ok(())
    }

    /// Packed as AAC, from before when it is still there.
    /// `far` hears how far it is; when `over` says so it is given up.
    pub fn packed(
        &self,
        bits: u32,
        h: &Hands,
        far: &dyn Fn(f64),
        over: &dyn Fn() -> bool,
    ) -> Result<Packets, Stop> {
        let key = |i: usize| Key::of(&("aac", VERSION, self.key, bits, i));
        if let Some(there) = Packets::kept(self, bits, h.pieces, &key) {
            return Ok(there);
        }
        let odd = |e: String| cannot("The sound cannot be packed", &e);
        let mut aac = Aac::new(bits).map_err(odd)?;
        let mut packets = Packets::new(self, bits, aac.about());
        let (mut data, mut from) = (Vec::new(), 0);
        let mut keep = |aac: &mut Aac, packets: &mut Packets, last: bool| -> Result<(), Stop> {
            for p in aac.take() {
                packets.sizes.push(p.len() as u32);
                data.extend(p);
            }
            if packets.sizes.len() - from < PACKETS && !last {
                return Ok(());
            }
            h.known.same()?;
            let key = key(packets.keys.len());
            let sizes = packets.sizes[from..].to_vec();
            let (about, sum) = (packets.about.clone(), sum(&data));
            let head = Head { about, sizes, last, sum };
            h.pieces.put(key, &head, &data).map_err(|e| unwritten(&h.pieces.path(key), &e))?;
            packets.keys.push((key, sum));
            from = packets.sizes.len();
            data.clear();
            Ok(())
        };
        self.all(h, |some, part| {
            if over() {
                return Err(Stop::End);
            }
            aac.give(some).map_err(odd)?;
            far(part);
            keep(&mut aac, &mut packets, false)
        })?;
        aac.end().map_err(odd)?;
        keep(&mut aac, &mut packets, true)?;
        Ok(packets)
    }
}

/// Sound that is packed, in the folder of pieces.
#[derive(Debug, Clone, PartialEq)]
pub struct Packets {
    about: Vec<u8>,
    bits: u32,
    length: u64,
    sizes: Vec<u32>,
    /// Its parts, and the sum of each.
    pub keys: Vec<(Key, u64)>,
}

/// What is known of one part of it.
#[derive(Serialize, Deserialize)]
struct Head {
    about: Vec<u8>,
    sizes: Vec<u32>,
    last: bool,
    sum: u64,
}

impl Packets {
    fn new(voice: &Voice, bits: u32, about: Vec<u8>) -> Self {
        let (sizes, keys) = (Vec::new(), Vec::new());
        Self { about, bits, length: voice.part.length, sizes, keys }
    }

    fn kept(v: &Voice, bits: u32, all: &Pieces, key: &dyn Fn(usize) -> Key) -> Option<Self> {
        let mut found = Self::new(v, bits, Vec::new());
        loop {
            let key = key(found.keys.len());
            let head: Head = all.about(key)?;
            found.keys.push((key, head.sum));
            found.sizes.extend(head.sizes);
            found.about = head.about;
            if head.last {
                return Some(found);
            }
        }
    }

    /// As it goes into a file.
    pub fn table(&self) -> mp4::Sound<'_> {
        mp4::Sound {
            about: &self.about,
            bits: self.bits,
            all: &self.sizes,
            skip: SKIP,
            length: self.length,
        }
    }
}
