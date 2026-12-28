//! Listening to one sound at a time, for the Content panel. Decoding and
//! output happen on threads of their own; the one here starts them, follows
//! how far the sound is and sleeps while nothing plays. The sound goes to the
//! system's output device and follows when that changes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use kira::backend::{Backend, DefaultBackend};
use kira::sound::PlaybackState;
use kira::sound::streaming::{StreamingSoundData, StreamingSoundHandle};
use kira::{AudioManager, AudioManagerSettings, Decibels, Frame, Tween};

use crate::waves::Decoder;

/// How often the position is looked at while a sound plays.
const STEP: Duration = Duration::from_millis(15);
/// How long the output stays open with nothing playing.
const REST: Duration = Duration::from_secs(15);
/// Short enough to feel instant, long enough not to click.
const FADE: Duration = Duration::from_millis(12);

/// What is heard now. Times are in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    /// The file last asked for, until it is stopped.
    pub path: Option<PathBuf>,
    /// Asked for and not heard yet.
    pub starting: bool,
    pub playing: bool,
    pub position: f64,
    /// 0 until it is known.
    pub length: f64,
    /// Why it cannot be heard, in words for the user.
    pub error: Option<String>,
}

enum Ask {
    Play(PathBuf, f64),
    Pause,
    Resume,
    Stop,
    Seek(f64),
    Volume(f32),
}

/// Plays sounds; silent when dropped.
pub struct Listener {
    ask: mpsc::Sender<Ask>,
    now: Arc<Mutex<Now>>,
}

impl Default for Listener {
    fn default() -> Self {
        Self::new()
    }
}

impl Listener {
    /// Costs a sleeping thread until something is played.
    pub fn new() -> Self {
        Self::with::<DefaultBackend>(bhippi_protocol::quiet())
    }

    /// `quiet`: everything goes on, and nothing is heard.
    fn with<B: Backend + 'static>(quiet: bool) -> Self
    where
        B::Settings: Default,
        B::Error: std::fmt::Display,
    {
        let (ask, asked) = mpsc::channel();
        let now = Arc::new(Mutex::new(Now::default()));
        let shared = now.clone();
        let _ = std::thread::Builder::new().name("listen".into()).spawn(move || {
            Worker::<B> { asked, now: shared, output: None, sound: None, volume: 1., quiet }.run();
        });
        Self { ask, now }
    }

    fn change(&self, f: impl FnOnce(&mut Now)) {
        f(&mut self.now.lock().unwrap_or_else(|e| e.into_inner()));
    }

    pub fn now(&self) -> Now {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Plays a file from a part of its length (0 to 1), in place of the one
    /// before.
    pub fn play(&self, path: &Path, from: f64) {
        self.change(|n| {
            *n = Now { path: Some(path.into()), starting: true, ..Now::default() };
        });
        let _ = self.ask.send(Ask::Play(path.into(), from.clamp(0., 1.)));
    }

    pub fn pause(&self) {
        let _ = self.ask.send(Ask::Pause);
    }

    /// Goes on where it was paused, or from the start when it had ended.
    pub fn resume(&self) {
        self.change(|n| {
            n.starting = n.path.is_some() && !n.playing;
            n.error = None;
        });
        let _ = self.ask.send(Ask::Resume);
    }

    pub fn stop(&self) {
        self.change(|n| *n = Now::default());
        let _ = self.ask.send(Ask::Stop);
    }

    /// Goes to a part of the length, 0 to 1.
    pub fn seek(&self, to: f64) {
        let to = to.clamp(0., 1.);
        self.change(|n| n.position = to * n.length);
        let _ = self.ask.send(Ask::Seek(to));
    }

    /// 0 is silent, 1 as recorded; the steps between sound even.
    pub fn set_volume(&self, volume: f32) {
        let _ = self.ask.send(Ask::Volume(volume.clamp(0., 1.)));
    }
}

/// Feeds the output. A file that breaks off goes on as silence (the output
/// waits for ever otherwise) and tells where it really ended.
struct Feed {
    file: PathBuf,
    sound: Decoder,
    frames: u64,
    at: u64,
    end: Arc<AtomicU64>,
}

impl kira::sound::streaming::Decoder for Feed {
    type Error = String;

    fn sample_rate(&self) -> u32 {
        self.sound.rate
    }

    fn num_frames(&self) -> usize {
        self.frames as usize
    }

    fn decode(&mut self) -> Result<Vec<Frame>, String> {
        let Some((samples, n)) = self.sound.next() else {
            self.end.fetch_min(self.at, Ordering::Relaxed);
            return Ok(vec![Frame::ZERO; 4096]);
        };
        let frames: Vec<Frame> = samples.chunks_exact(n).map(stereo).collect();
        self.at += frames.len() as u64;
        Ok(frames)
    }

    fn seek(&mut self, index: usize) -> Result<usize, String> {
        self.at = match self.sound.seek((index as u64).min(self.frames.saturating_sub(1))) {
            Some(at) => at,
            // It cannot jump: from the start again, up to there.
            None => {
                self.sound = Decoder::open(&self.file)?;
                0
            }
        };
        Ok(self.at as usize)
    }
}

/// Any number of channels on two loudspeakers: left, right, centre, deep,
/// and the rest in turns left and right.
fn stereo(s: &[f32]) -> Frame {
    let (mut left, mut right) = match *s {
        [one] => (one, one),
        [l, r, ..] => (l, r),
        [] => (0., 0.),
    };
    if s.len() > 2 {
        let (middle, rest) = match s.len() {
            3 => (s[2], &s[3..]),
            4 => (0., &s[2..]),
            5 => (s[2], &s[3..]),
            _ => (s[2], &s[4..]),
        };
        left += 0.7 * middle + 0.7 * rest.iter().step_by(2).sum::<f32>();
        right += 0.7 * middle + 0.7 * rest.iter().skip(1).step_by(2).sum::<f32>();
        (left, right) = (left * 0.6, right * 0.6);
    }
    let clean = |v: f32| if v.is_finite() { v.clamp(-1., 1.) } else { 0. };
    Frame { left: clean(left), right: clean(right) }
}

fn loudness(volume: f32) -> Decibels {
    let v = volume * volume;
    if v < 1e-3 { Decibels::SILENCE } else { Decibels(20. * v.log10()) }
}

fn fade() -> Tween {
    Tween { duration: FADE, ..Tween::default() }
}

struct Sound {
    handle: StreamingSoundHandle<String>,
    rate: u32,
    frames: u64,
    end: Arc<AtomicU64>,
    /// A jump that the output has not made yet: where to, and since when.
    jump: Option<(f64, Instant)>,
}

struct Worker<B: Backend> {
    asked: mpsc::Receiver<Ask>,
    now: Arc<Mutex<Now>>,
    output: Option<AudioManager<B>>,
    sound: Option<Sound>,
    volume: f32,
    quiet: bool,
}

impl<B: Backend> Worker<B>
where
    B::Settings: Default,
    B::Error: std::fmt::Display,
{
    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn loud(&self) -> Decibels {
        loudness(if self.quiet { 0. } else { self.volume })
    }

    fn run(mut self) {
        // Dropping an output waits for its thread, so it happens here too.
        loop {
            let playing = self.now().playing;
            let next = if playing {
                self.asked.recv_timeout(STEP)
            } else if self.output.is_some() {
                self.asked.recv_timeout(REST)
            } else {
                self.asked.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            match next {
                Ok(first) => {
                    // Dragging asks faster than it can be followed: only the
                    // last of several jumps counts.
                    let mut asks = vec![first];
                    asks.extend(self.asked.try_iter());
                    for i in 0..asks.len() {
                        let again = matches!(
                            (&asks[i], asks.get(i + 1)),
                            (Ask::Seek(_), Some(Ask::Seek(_)))
                                | (_, Some(Ask::Play(..) | Ask::Stop))
                        );
                        if !again || matches!(asks[i], Ask::Volume(_)) {
                            self.act(&asks[i]);
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) if playing => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    (self.sound, self.output) = (None, None);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.silence();
                    if playing {
                        std::thread::sleep(FADE * 2);
                    }
                    return;
                }
            }
            self.follow();
        }
    }

    fn silence(&mut self) {
        if let Some(mut s) = self.sound.take() {
            s.handle.stop(fade());
        }
    }

    fn act(&mut self, ask: &Ask) {
        match ask {
            Ask::Play(path, from) => self.start(path, |length| from * length),
            Ask::Stop => self.silence(),
            Ask::Pause => {
                if let Some(s) = &mut self.sound {
                    s.handle.pause(fade());
                }
                let mut n = self.now();
                (n.playing, n.starting) = (false, false);
            }
            Ask::Resume => match &mut self.sound {
                Some(s) => {
                    s.handle.resume(fade());
                    let mut n = self.now();
                    (n.playing, n.starting) = (true, false);
                }
                None => {
                    let (path, at) = {
                        let n = self.now();
                        (n.path.clone(), n.position)
                    };
                    if let Some(path) = path {
                        self.start(&path, |_| at);
                    }
                }
            },
            Ask::Seek(to) => {
                let length = self.now().length;
                if let Some(s) = &mut self.sound {
                    s.handle.seek_to(to * length);
                    s.jump = Some((to * length, Instant::now()));
                }
                self.now().position = to * length;
            }
            Ask::Volume(v) => {
                self.volume = *v;
                let loud = self.loud();
                if let Some(s) = &mut self.sound {
                    s.handle.set_volume(loud, fade());
                }
            }
        }
    }

    fn start(&mut self, path: &Path, at: impl Fn(f64) -> f64) {
        self.silence();
        let begun = self.begin(path, at);
        let mut n = self.now.lock().unwrap_or_else(|e| e.into_inner());
        // Another file may have been asked for meanwhile.
        if n.path.as_deref() != Some(path) {
            return;
        }
        n.starting = false;
        match begun {
            Ok((sound, position)) => {
                n.length = sound.frames as f64 / f64::from(sound.rate);
                (n.playing, n.position, n.error) = (true, position, None);
                self.sound = Some(sound);
            }
            Err(e) => (n.playing, n.error) = (false, Some(e)),
        }
    }

    fn begin(&mut self, path: &Path, at: impl Fn(f64) -> f64) -> Result<(Sound, f64), String> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut sound = Decoder::open(path)?;
        let frames = match sound.said {
            Some(n) => n,
            None => Decoder::open(path)?.count(),
        };
        if frames == 0 || sound.next().is_none() {
            return Err(format!("{name} has no sound in it."));
        }
        let rate = sound.rate;
        let length = frames as f64 / f64::from(rate);
        let position = at(length);
        // At the very end there is nothing left to hear.
        let position = if position > length - 0.02 { 0. } else { position.max(0.) };
        let end = Arc::new(AtomicU64::new(frames));
        let feed = Feed { file: path.into(), sound, frames, at: 0, end: end.clone() };
        let data =
            StreamingSoundData::from_decoder(feed).start_position(position).volume(self.loud());
        if self.output.is_none() {
            let made = AudioManager::<B>::new(AudioManagerSettings::default());
            self.output = Some(made.map_err(|e| {
                eprintln!("listen: no output: {e}");
                "No sound output was found. Connect speakers or headphones and try again."
            })?);
        }
        let output = self.output.as_mut().ok_or("No sound output was found.")?;
        let handle = output.play(data).map_err(|_| format!("{name} cannot be played."))?;
        Ok((Sound { handle, rate, frames, end, jump: None }, position))
    }

    /// Takes over how far the sound is.
    fn follow(&mut self) {
        let Some(s) = &mut self.sound else { return };
        let end = s.end.load(Ordering::Relaxed);
        let (at, length) = (s.handle.position(), end as f64 / f64::from(s.rate));
        let failed = s.handle.pop_error();
        if let Some((to, since)) = s.jump {
            let there = at >= to - 0.05 && at <= to + since.elapsed().as_secs_f64() + 0.05;
            if there || since.elapsed() > Duration::from_secs(2) {
                s.jump = None;
            }
        }
        let jumping = s.jump.is_some();
        let over = !jumping && (s.handle.state() == PlaybackState::Stopped || at >= length);
        let mut n = self.now.lock().unwrap_or_else(|e| e.into_inner());
        n.length = length;
        if failed.is_some() || over {
            // Ready to be heard again from the start.
            (n.playing, n.starting, n.position) = (false, false, 0.);
            n.error = failed;
            drop(n);
            self.silence();
        } else if n.playing && !jumping {
            n.position = at.min(length);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waves::tests::{SAMPLES, tone, wav};
    use kira::backend::Renderer;
    use std::sync::atomic::AtomicBool;

    /// An output that plays at the right speed into memory.
    struct Tape {
        stop: Arc<AtomicBool>,
    }

    static HEARD: Mutex<Vec<f32>> = Mutex::new(Vec::new());
    static ONE: Mutex<()> = Mutex::new(());

    impl Backend for Tape {
        type Settings = ();
        type Error = String;

        fn setup((): (), _: usize) -> Result<(Self, u32), String> {
            Ok((Self { stop: Arc::default() }, 48000))
        }

        fn start(&mut self, mut out: Renderer) -> Result<(), String> {
            let stop = self.stop.clone();
            std::thread::spawn(move || {
                let (began, mut done) = (Instant::now(), 0);
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                    let due = (began.elapsed().as_secs_f64() * 48000.) as usize;
                    let mut buffer = vec![0.; (due - done) * 2];
                    done = due;
                    out.on_start_processing();
                    out.process(&mut buffer, 2);
                    HEARD.lock().unwrap().extend(buffer);
                }
            });
            Ok(())
        }
    }

    impl Drop for Tape {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    struct Deaf;

    impl Backend for Deaf {
        type Settings = ();
        type Error = String;

        fn setup((): (), _: usize) -> Result<(Self, u32), String> {
            Err("no device".into())
        }

        fn start(&mut self, _: Renderer) -> Result<(), String> {
            Ok(())
        }
    }

    fn wait(l: &Listener, what: &str, f: impl Fn(&Now) -> bool) -> Now {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(8) {
            let n = l.now();
            if f(&n) {
                return n;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        panic!("{what} did not happen: {:?}", l.now());
    }

    fn file(name: &str, bytes: &[u8]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bhippi-listen-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(name), bytes).unwrap();
        d.join(name)
    }

    /// The left channel without the silence round it.
    fn heard() -> Vec<f32> {
        let all: Vec<f32> = HEARD.lock().unwrap().iter().step_by(2).copied().collect();
        let first = all.iter().position(|v| v.abs() > 0.01).unwrap_or(all.len());
        let last = all.iter().rposition(|v| v.abs() > 0.01).map_or(first, |l| l + 1);
        all[first..last].to_vec()
    }

    #[test]
    fn what_is_heard_is_the_sound_without_gaps() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let l = Listener::with::<Tape>(false);
        let tone = file("tone.wav", &wav(44100, 1, 44100, |t, _| 0.5 * tone(t)));
        let samples = SAMPLES.map(|(name, b)| file(&format!("tone.{name}"), b));
        for path in std::iter::once(&tone).chain(&samples) {
            HEARD.lock().unwrap().clear();
            l.play(path, 0.);
            assert!(l.now().starting);
            let n = wait(&l, "playing", |n| n.playing && n.position > 0.2);
            assert!((n.length - 1.).abs() < 0.06 && n.path.as_ref() == Some(path), "{n:?}");
            let n = wait(&l, "the end", |n| !n.playing);
            assert_eq!((n.position, n.error), (0., None));
            let h = heard();
            let long = h.len() as f64 / 48000.;
            assert!((long - 1.).abs() < 0.06, "{path:?}: heard for {long} s");
            // 440 waves, and never a hole of more than a few samples in them.
            let ups = h.windows(2).filter(|w| w[0] <= 0. && w[1] > 0.).count();
            assert!(ups.abs_diff(440) < 26, "{path:?}: {ups}");
            let hole = h.split(|v| v.abs() > 0.02).map(<[f32]>::len).max().unwrap_or(0);
            assert!(hole < 60, "{path:?}: silent for {hole} samples");
        }
        // Heard again after the end.
        l.resume();
        wait(&l, "playing again", |n| n.playing && n.position > 0.05);
    }

    #[test]
    fn it_pauses_jumps_changes_and_says_what_is_wrong() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let l = Listener::with::<Tape>(false);
        // Louder towards the end, so the place can be heard.
        let long = file("long.wav", &wav(22050, 2, 22050 * 20, |t, _| t / 20. * tone(t)));
        l.play(&long, 0.5);
        let n = wait(&l, "playing", |n| n.playing && n.position > 10.1);
        assert!(n.position < 11. && (n.length - 20.).abs() < 0.01);
        l.pause();
        let at = wait(&l, "the pause", |n| !n.playing).position;
        std::thread::sleep(Duration::from_millis(80));
        HEARD.lock().unwrap().clear();
        std::thread::sleep(Duration::from_millis(120));
        assert!(l.now().position == at && heard().is_empty(), "quiet and still");
        // Jumping while paused, then on from there.
        (0..50).for_each(|i| l.seek(f64::from(i) / 100.));
        l.seek(0.9);
        assert!((l.now().position - 18.).abs() < 0.01);
        l.resume();
        let n = wait(&l, "going on", |n| n.playing && n.position > 18.1);
        assert!(n.position < 19.);
        std::thread::sleep(Duration::from_millis(60));
        HEARD.lock().unwrap().clear();
        std::thread::sleep(Duration::from_millis(100));
        let top = heard().iter().fold(0f32, |a, v| a.max(*v));
        assert!((0.85..=1.).contains(&top), "{top}");
        l.seek(0.1);
        wait(&l, "back", |n| n.position > 2.05 && n.position < 3.);
        l.set_volume(0.);
        std::thread::sleep(Duration::from_millis(80));
        HEARD.lock().unwrap().clear();
        std::thread::sleep(Duration::from_millis(60));
        assert!(heard().is_empty(), "volume 0 is silent");
        // Another one takes its place; broken ones say so and stay quiet.
        let junk = file("junk.mp3", b"nothing to hear here");
        l.play(&junk, 0.);
        let n = wait(&l, "the fault", |n| n.error.is_some());
        assert!(!n.playing && !n.starting && n.error.unwrap().contains("junk.mp3 is damaged"));
        let mut cut = wav(22050, 1, 22050 * 10, |t, _| tone(t));
        cut.truncate(44 + 22050);
        l.play(&file("cut.wav", &cut), 0.);
        wait(&l, "playing", |n| n.playing);
        let began = Instant::now();
        wait(&l, "its early end", |n| !n.playing && !n.starting);
        assert!(began.elapsed() < Duration::from_millis(1500), "{:?}", began.elapsed());
        l.stop();
        assert_eq!(l.now(), Now::default());
        let deaf = Listener::with::<Deaf>(false);
        deaf.play(&long, 0.);
        let n = wait(&deaf, "no device", |n| n.error.is_some());
        assert!(n.error.unwrap().starts_with("No sound output"));
    }

    /// With the PC's own output, too quiet to notice: its clock moves the
    /// position. By hand: `cargo test -p bhippi-game --lib real -- --ignored`.
    #[test]
    #[ignore = "needs an output device"]
    fn the_real_output_plays_at_the_right_speed() {
        let l = Listener::new();
        l.set_volume(0.05);
        l.play(&file("real.wav", &wav(44100, 2, 44100 * 4, |t, _| 0.2 * tone(t))), 0.);
        let asked = Instant::now();
        let a = wait(&l, "playing", |n| n.position > 0.3).position;
        eprintln!(
            "heard {:?} after asking",
            asked.elapsed().saturating_sub(Duration::from_secs_f64(a))
        );
        let began = Instant::now();
        std::thread::sleep(Duration::from_secs(2));
        let (b, took) = (l.now().position, began.elapsed().as_secs_f64());
        eprintln!("{took:.3} s took {:.3} s of the sound", b - a);
        assert!((b - a - took).abs() < 0.1);
    }
}
