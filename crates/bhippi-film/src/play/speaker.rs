//! The way to the speakers: samples wait in a row that neither side ever has
//! to stand still for, and the sound card takes from it when it needs some.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};

use super::clock::Clock;
use crate::sound::{RATE, Stereo};
use crate::ticks;

/// Samples that are made and given together: a hundredth of a second.
pub const PIECE: usize = 480;
/// So many pieces fit into the row.
const ROOM: usize = 32;
/// One sample, in ticks.
pub const PER: i64 = ticks::SECOND / RATE as i64;
/// How much louder or quieter from one sample to the next: from nothing to
/// all in five thousandths of a second. Faster than that knocks.
const SOFT: f32 = 1.0 / 240.0;

pub struct Piece {
    /// Whose it is. What belongs to an earlier turn is not played any more.
    pub turn: u64,
    /// When its first sample is due in the run.
    pub at: i64,
    pub speed: f64,
    pub samples: Vec<Stereo>,
}

/// What the sound card's thread and the others have in common.
pub struct Shared {
    pub turn: AtomicU64,
    volume: AtomicU32,
    /// The loudest sample since somebody asked, left and right.
    loud: [AtomicU32; 2],
    /// How often the sound card asked for samples so far.
    calls: AtomicU64,
    pub clock: Arc<Clock>,
}

impl Shared {
    pub fn new(clock: Arc<Clock>) -> Self {
        let volume = AtomicU32::new(1f32.to_bits());
        let (turn, calls) = (AtomicU64::new(0), AtomicU64::new(0));
        Self { turn, volume, loud: Default::default(), calls, clock }
    }

    pub fn calls(&self) -> u64 {
        self.calls.load(Ordering::Acquire)
    }

    /// How loud it was since the last time, left and right, whatever the
    /// volume is.
    pub fn loud(&self) -> Stereo {
        self.loud.each_ref().map(|l| f32::from_bits(l.swap(0, Ordering::Relaxed)))
    }

    pub fn set_volume(&self, v: f32) {
        self.volume.store(v.clamp(0.0, 4.0).to_bits(), Ordering::Relaxed);
    }
}

/// The end of the row at the sound card.
pub struct Line {
    pieces: Consumer<Piece>,
    empty: Producer<Vec<Stereo>>,
    now: Option<Piece>,
    used: usize,
    /// How loud the last sample was made.
    loud: f32,
    /// The last sample, and after the row ran dry what is left of it.
    tail: Stereo,
    shared: Arc<Shared>,
}

/// The other end.
pub struct Row {
    pieces: Producer<Piece>,
    empty: Consumer<Vec<Stereo>>,
}

pub fn row(shared: &Arc<Shared>) -> (Row, Line) {
    let (pieces, out) = RingBuffer::new(ROOM);
    let (back, empty) = RingBuffer::new(ROOM * 2);
    let line = Line {
        pieces: out,
        empty: back,
        now: None,
        used: 0,
        loud: 0.0,
        tail: [0.0; 2],
        shared: shared.clone(),
    };
    (Row { pieces, empty }, line)
}

impl Row {
    pub fn waiting(&self) -> usize {
        ROOM - self.pieces.slots()
    }

    pub fn full(&self) -> bool {
        self.pieces.is_full()
    }

    /// Room for the samples of a piece.
    pub fn samples(&mut self) -> Vec<Stereo> {
        self.empty.pop().unwrap_or_else(|_| vec![[0.0; 2]; PIECE])
    }

    pub fn push(&mut self, p: Piece) {
        let _ = self.pieces.push(p);
    }
}

impl Line {
    /// So many pieces that will be played.
    #[cfg(test)]
    pub fn waiting(&mut self) -> usize {
        let turn = self.shared.turn.load(Ordering::Acquire);
        let all = self.pieces.read_chunk(self.pieces.slots()).unwrap();
        let (a, b) = all.as_slices();
        a.iter().chain(b).filter(|p| p.turn == turn).count()
    }

    /// Fills what the sound card asks for. Its first sample is heard `when`.
    /// It must never wait: no lock, no memory, no disk.
    pub fn fill(&mut self, out: &mut [Stereo], when: i64) {
        out.fill([0.0; 2]);
        self.shared.calls.fetch_add(1, Ordering::Release);
        let turn = self.shared.turn.load(Ordering::Acquire);
        let volume = f32::from_bits(self.shared.volume.load(Ordering::Relaxed));
        let (mut done, mut first, mut to) = (0, None, 0);
        while done < out.len() {
            if self.now.is_none() {
                (self.now, self.used) = (self.pieces.pop().ok(), 0);
            }
            let Some(p) = &self.now else { break };
            let mine = p.turn == turn;
            let mut n = (p.samples.len() - self.used).min(out.len() - done);
            if mine {
                let at = |i: usize| p.at + (i as f64 * PER as f64 * p.speed) as i64;
                first.get_or_insert((at(self.used), when + done as i64 * PER, p.speed));
                to = at(self.used + n);
            } else {
                // What was cut off gets quiet, and no more of it.
                n = n.min((self.loud / SOFT).ceil() as usize);
            }
            let want = if mine { volume } else { 0.0 };
            if mine {
                let some = &p.samples[self.used..][..n];
                for (i, loud) in self.shared.loud.iter().enumerate() {
                    let most = some.iter().map(|s| s[i].abs()).fold(0.0, f32::max);
                    // Numbers from 0 on are in the same order as their bits.
                    loud.fetch_max(most.to_bits(), Ordering::Relaxed);
                }
            }
            for (out, s) in out[done..][..n].iter_mut().zip(&p.samples[self.used..]) {
                self.loud += (want - self.loud).clamp(-SOFT, SOFT);
                *out = s.map(|v| v * self.loud);
            }
            (done, self.used) = (done + n, self.used + n);
            if (!mine && self.loud == 0.0) || self.used == p.samples.len() {
                let used = self.now.take();
                used.map(|p| self.empty.push(p.samples));
            }
        }
        if done > 0 {
            self.tail = out[done - 1];
        }
        if done < out.len() {
            // It ran dry in the middle of a sound. The last sample fades, or
            // it would knock; what comes next begins softly.
            self.loud = 0.0;
            for out in &mut out[done..] {
                self.tail = self.tail.map(|v| v * 0.98);
                *out = self.tail;
            }
        }
        if let Some((at, when, speed)) = first {
            self.shared.clock.sound(turn, at, when, speed, to);
        }
    }
}

/// The speakers the computer uses now.
pub struct Speaker {
    stream: cpal::Stream,
    lost: Arc<AtomicBool>,
}

impl Speaker {
    pub fn open(mut line: Line) -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("no speakers")?;
        let config = cpal::StreamConfig {
            channels: 2,
            sample_rate: RATE,
            buffer_size: cpal::BufferSize::Default,
        };
        let lost = Arc::new(AtomicBool::new(false));
        let gone = lost.clone();
        let time = line.shared.clock.time.clone();
        let mut first = true;
        let quiet = bhippi_protocol::quiet();
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |out, info| {
                    let (out, t) = (out.as_chunks_mut::<2>().0, info.timestamp());
                    let ahead = if std::mem::take(&mut first) {
                        hurry();
                        // It has not begun, so it cannot know. It asks again
                        // before these are over, and knows by then.
                        out.len() as i64 * PER
                    } else {
                        let ahead = t.playback.duration_since(t.callback).as_nanos();
                        ticks::of(ahead as i64, 1_000_000_000)
                    };
                    line.fill(out, time.now() + ahead);
                    if quiet {
                        out.fill([0.0; 2]);
                    }
                },
                move |e| {
                    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
                    // These it gets over by itself.
                    if !matches!(e.kind(), DeviceChanged | RealtimeDenied | Xrun) {
                        gone.store(true, Ordering::Release);
                    }
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        Ok(Self { stream, lost })
    }

    pub fn play(&self, on: bool) {
        let done = if on { self.stream.play() } else { self.stream.pause() };
        if done.is_err() {
            self.lost.store(true, Ordering::Release);
        }
    }

    /// They were unplugged, or others are used now.
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }
}

/// This thread goes before all others: a computer that is busy must not make
/// the sound stutter.
fn hurry() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
        let mut task = 0;
        // SAFETY: a plain call with a name that lives forever. The thread
        // keeps it until it ends, which gives it back.
        let _ = unsafe { AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut task) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::clock::Time;

    fn piece(turn: u64, at: i64, value: f32) -> Piece {
        Piece { turn, at, speed: 1.0, samples: vec![[value; 2]; PIECE] }
    }

    fn loudest_step(s: &[Stereo]) -> f32 {
        s.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn it_begins_and_ends_softly() {
        let (time, hand) = Time::by_hand();
        let clock = Arc::new(Clock::new(time));
        let shared = Arc::new(Shared::new(clock.clone()));
        let (mut row, mut line) = row(&shared);
        let mut out = vec![[0.0; 2]; 1_000];
        line.fill(&mut out, 0);
        assert!(out.iter().all(|s| *s == [0.0; 2]), "nothing there: silence");

        shared.turn.store(1, Ordering::Release);
        clock.stand(1, 100 * PER);
        (0..6).for_each(|i| row.push(piece(1, (100 + i * PIECE as i64) * PER, 0.8)));
        assert_eq!(row.waiting(), 6);
        hand.store(50 * PER, Ordering::SeqCst);
        line.fill(&mut out, 500 * PER);
        assert!(loudest_step(&out) < 0.8 * SOFT * 1.01 && out[999] == [0.8; 2]);
        // The first sample is heard when the sound card said.
        assert_eq!(clock.now(), 100 * PER);
        hand.store(700 * PER, Ordering::SeqCst);
        assert_eq!(clock.now(), 300 * PER);

        // Quieter in the middle: no knock either.
        assert_eq!((shared.loud(), shared.loud()), ([0.8; 2], [0.0; 2]));
        shared.set_volume(0.25);
        line.fill(&mut out, 1_500 * PER);
        assert_eq!(shared.loud(), [0.8; 2], "the volume does not count");
        assert!(loudest_step(&out) < 0.8 * SOFT * 1.01);
        assert!((out[999][1] - 0.2).abs() < 1e-6);

        // Another turn: the old one fades, the new one begins at once.
        let before = out[999][0];
        shared.turn.store(2, Ordering::Release);
        clock.stand(2, 0);
        row.push(piece(2, 0, -0.8));
        line.fill(&mut out, 2_500 * PER);
        assert!((out[0][0] - before).abs() < 0.8 * SOFT * 1.01 && loudest_step(&out) < 0.02);
        let begin = out.iter().position(|s| s[0] < 0.0).unwrap();
        assert!(begin <= 62, "the old one is quiet after {begin}");
        // Only what was given is heard, then the clock waits.
        assert!(out[999][0].abs() < 1e-3, "{:?}", out[999]);
        hand.store(9_000 * PER, Ordering::SeqCst);
        assert_eq!(clock.now(), PIECE as i64 * PER);
        assert_eq!(row.waiting(), 0);
        assert_eq!(row.samples().len(), PIECE);
    }

    /// Makes no sound: it is turned down to nothing.
    #[test]
    #[ignore = "needs speakers"]
    fn real_speakers_keep_time() {
        let clock = Arc::new(Clock::new(Time::real()));
        let shared = Arc::new(Shared::new(clock.clone()));
        shared.set_volume(0.0);
        let (mut row, line) = row(&shared);
        let begun = clock.time.now();
        let speaker = Speaker::open(line).unwrap();
        let opened = clock.time.now();
        shared.turn.store(1, Ordering::Release);
        clock.stand(1, 0);
        speaker.play(true);
        let (mut i, mut first, mut worst) = (0, None, [0f64; 2]);
        let mut last = 0;
        while i < 1_000 {
            while row.waiting() < 8 {
                row.push(piece(1, i * PIECE as i64 * PER, 0.5));
                i += 1;
            }
            let (now, at) = (clock.time.now(), clock.now());
            assert!(at >= last - ticks::of(3, 1_000), "it went back: {last} to {at}");
            last = at;
            if at > 0 {
                let first = *first.get_or_insert(now - at);
                let off = ticks::seconds(now - at - first) * 1000.0;
                worst = [worst[0].min(off), worst[1].max(off)];
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        let ms = |t: i64| ticks::seconds(t) * 1000.0;
        println!("opened in {:.1} ms", ms(opened - begun));
        println!("first sound heard after {:.1} ms", ms(first.unwrap() - opened));
        println!("ten seconds: {:.2} to {:.2} ms off the computer's clock", worst[0], worst[1]);
        assert!(!speaker.lost());
    }
}
