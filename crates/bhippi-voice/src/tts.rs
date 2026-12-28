//! Spoken replies: Deepgram's Aura voices when a key is saved (falling back
//! to Windows when Deepgram fails), or Windows speech synthesis
//! (`Windows.Media.SpeechSynthesis`, the local voices in Settings › Time &
//! language › Speech).
//!
//! The [`Speaker`] reads a queue of sentences on its own thread: while one
//! plays, the next is made, so a reply streaming in is heard sentence by
//! sentence without gaps. Sound goes through `cpal` (the speaker chosen in
//! Settings › Voice, else the Windows default), which lets it report how
//! loud it is right now (the conversation tells its echo from the user's
//! voice with that) and fade out when the user talks over it. `PlaySound`
//! is the fallback when no output stream opens. [`Speaker::stop`] takes
//! effect in the audio callback at once, even while the next sentence is
//! still being made.
//!
//! Sound cues (see [`crate::sounds`]) share the queue, so they never overlap
//! Bhippi's voice, but a stop leaves them alone: the "ended" sound queued
//! right after the voice is cut still plays.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use crate::VoiceError;

/// Text worth reading aloud: markdown marks, code blocks and links are
/// dropped, and long replies are cut after about `limit` characters at a
/// sentence end.
pub fn speakable(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.is_empty() || trimmed.starts_with('|') {
            continue;
        }
        let line = trimmed.trim_start_matches(['#', '>', '-', '*', ' ']).trim();
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&strip_inline(line));
    }
    if out.chars().count() <= limit {
        return out;
    }
    let cut: String = out.chars().take(limit).collect();
    match cut.rfind(['.', '!', '?']) {
        Some(end) if end > limit / 3 => cut[..=end].to_string(),
        _ => format!("{}…", cut.trim_end()),
    }
}

/// Removes `**`, `_`, backticks, and `[text](url)` → `text`.
pub(crate) fn strip_inline(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '`' | '_' => {}
            '[' => {
                let mut label = String::new();
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                    label.push(c);
                }
                if chars.peek() == Some(&'(') {
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
                out.push_str(&label);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Who reads a reply.
#[derive(Clone, PartialEq, Eq)]
pub enum Voice {
    Windows,
    /// Deepgram Aura with the user's key and a voice id ("thalia").
    Deepgram {
        key: String,
        voice: String,
    },
}

impl std::fmt::Debug for Voice {
    // Never shows the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Windows => f.write_str("Windows"),
            Self::Deepgram { voice, .. } => write!(f, "Deepgram({voice})"),
        }
    }
}

/// What the speaker tells its owner.
#[derive(Debug, Clone, PartialEq)]
pub enum SpeakerEvent {
    /// A sentence started playing.
    Started(String),
    /// Nothing is queued or playing any more.
    Idle,
    /// Something failed (worded for the user).
    Error(String),
}

/// Playback at or below this level is silence, in dBFS.
pub const SILENT_DB: f32 = -120.;
/// The level assumed while `PlaySound` plays (it reports none).
const FALLBACK_DB: f32 = -20.;
/// The reference audio kept for the echo canceller (one second).
const PLAYED_KEEP: usize = 16_000;
/// The reference's sample rate.
const PLAYED_RATE: f64 = 16_000.;
/// How long the Windows voice stands in before Deepgram is tried again.
const DEEPGRAM_RETRY: Duration = Duration::from_secs(60);
/// How often the speaker thread looks at a playing sound.
const TICK: Duration = Duration::from_millis(15);

/// State shared with the audio callback, so a stop takes effect at once.
struct Shared {
    /// The playing sound's level, dBFS (f32 bits).
    level: AtomicU32,
    /// Bumped by every stop: a sound started before the bump fades out.
    generation: AtomicU64,
    /// How long that fade takes, in milliseconds.
    fade_ms: AtomicU32,
    /// Something is queued or playing.
    busy: AtomicBool,
    /// The output device in use (headphones or speakers).
    output: Mutex<Option<String>>,
    /// What was played, 16 kHz mono, oldest first: the echo canceller's
    /// reference. Sound cues are not in it (the mic is not listened to
    /// while they play).
    played: Mutex<VecDeque<f32>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            level: AtomicU32::new(SILENT_DB.to_bits()),
            generation: AtomicU64::new(0),
            fade_ms: AtomicU32::new(0),
            busy: AtomicBool::new(false),
            output: Mutex::new(None),
            played: Mutex::new(VecDeque::new()),
        }
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn set_level(&self, db: f32) {
        self.level.store(db.to_bits(), Ordering::Relaxed);
    }

    fn set_output(&self, name: Option<String>) {
        *self.output.lock().unwrap_or_else(PoisonError::into_inner) = name;
    }
}

/// One sentence to read, or a sound cue to play.
struct Item {
    what: What,
    /// The output device by name (`None`: the Windows default).
    device: Option<String>,
}

enum What {
    Speech {
        text: String,
        voice: Voice,
    },
    /// A ready WAV (a sound cue): not faded or dropped by a stop.
    Cue(Vec<u8>),
}

impl Item {
    fn is_cue(&self) -> bool {
        matches!(self.what, What::Cue(_))
    }
}

enum Command {
    Say(Item),
    /// Everything queued is dropped (the playing sound fades by itself).
    Stop,
}

/// Reads sentences aloud, one after the other, on its own thread.
pub struct Speaker {
    tx: mpsc::Sender<Command>,
    shared: Arc<Shared>,
}

impl Speaker {
    /// `on_event` hears when sentences start, when it falls quiet, and
    /// about failures (no voices installed, …). It is called on the
    /// speaker's thread.
    pub fn new(on_event: impl Fn(SpeakerEvent) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared::new());
        let thread_shared = shared.clone();
        let _ = std::thread::Builder::new()
            .name("bhippi-speaker".into())
            .spawn(move || run(&rx, &thread_shared, &on_event));
        Self { tx, shared }
    }

    /// Reads `text` now: whatever was playing or queued stops.
    pub fn speak(&self, text: &str, device: Option<String>, voice: Voice) {
        self.stop(0);
        self.say(text, device, voice);
    }

    /// Reads `text` after whatever is queued (a reply's next sentence).
    pub fn say(&self, text: &str, device: Option<String>, voice: Voice) {
        self.shared.busy.store(true, Ordering::Release);
        let what = What::Speech { text: text.to_string(), voice };
        let _ = self.tx.send(Command::Say(Item { what, device }));
    }

    /// Plays a sound cue (a WAV) after whatever is queued. A stop does not
    /// drop or fade it.
    pub fn cue(&self, wav: Vec<u8>, device: Option<String>) {
        self.shared.busy.store(true, Ordering::Release);
        let _ = self.tx.send(Command::Say(Item { what: What::Cue(wav), device }));
    }

    /// Stops reading: the voice fades out over `fade_ms` (0: at once) and
    /// the queued sentences are dropped (sound cues stay).
    pub fn stop(&self, fade_ms: u32) {
        self.shared.fade_ms.store(fade_ms, Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.set_level(SILENT_DB);
        let _ = self.tx.send(Command::Stop);
    }

    /// How loud Bhippi's voice is right now (dBFS), `None` when silent.
    pub fn level_db(&self) -> Option<f32> {
        let db = f32::from_bits(self.shared.level.load(Ordering::Relaxed));
        (self.is_busy() && db > SILENT_DB).then_some(db)
    }

    /// Something is queued or playing.
    pub fn is_busy(&self) -> bool {
        self.shared.busy.load(Ordering::Acquire)
    }

    /// The next `n` samples of what was played (16 kHz mono), silence
    /// where nothing was. Older audio beyond a second is dropped.
    pub fn take_played(&self, n: usize) -> Vec<f32> {
        let mut ring = self.shared.played.lock().unwrap_or_else(PoisonError::into_inner);
        if ring.len() > PLAYED_KEEP {
            let extra = ring.len() - PLAYED_KEEP;
            ring.drain(..extra);
        }
        let take = n.min(ring.len());
        let mut out: Vec<f32> = ring.drain(..take).collect();
        out.resize(n, 0.);
        out
    }

    /// The output device the last sound played on.
    pub fn output_name(&self) -> Option<String> {
        self.shared.output.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// What is playing.
struct Current {
    generation: u64,
    kind: Playing,
    /// A sound cue (stops leave it playing).
    cue: bool,
}

enum Playing {
    /// An output stream; the callback says when the sound has ended.
    Stream { _stream: cpal::Stream, ended: Arc<AtomicBool> },
    /// A WAV in memory that `PlaySound` reads, until about `until`.
    Sound { _wav: Vec<u8>, until: Instant },
}

impl Current {
    /// The sound is over (ended, faded out, or a stop came).
    fn over(&self, shared: &Shared) -> bool {
        match &self.kind {
            Playing::Stream { ended, .. } => ended.load(Ordering::Acquire),
            Playing::Sound { until, .. } => {
                Instant::now() >= *until || (!self.cue && shared.generation() != self.generation)
            }
        }
    }
}

/// Health that is reported once until it changes.
#[derive(Default)]
struct Health {
    /// Deepgram failed (the user was told): not asked again before this.
    deepgram_down: Option<Instant>,
    /// The chosen speaker that went missing (said once).
    missing_speaker: Option<String>,
}

fn run(rx: &mpsc::Receiver<Command>, shared: &Arc<Shared>, on_event: &dyn Fn(SpeakerEvent)) {
    #[cfg(windows)]
    crate::windows_stt::init_com();
    let mut queue: VecDeque<Item> = VecDeque::new();
    // The next sentence, already made, with the generation it was made in.
    let mut ready: Option<(Item, Vec<u8>, u64)> = None;
    let mut current: Option<Current> = None;
    let mut health = Health::default();
    let mut was_busy = false;
    loop {
        let active = current.is_some() || ready.is_some() || !queue.is_empty();
        let first = if active {
            match rx.recv_timeout(TICK) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        };
        let commands: Vec<Command> = first.into_iter().chain(rx.try_iter()).collect();
        for command in commands {
            match command {
                Command::Say(item) => queue.push_back(item),
                Command::Stop => {
                    queue.retain(Item::is_cue);
                    if ready.as_ref().is_some_and(|(item, _, _)| !item.is_cue()) {
                        ready = None;
                    }
                    // A sentence started after the stop was asked for (it
                    // missed the fade): cut it now.
                    if current
                        .as_ref()
                        .is_some_and(|c| !c.cue && c.generation == shared.generation())
                    {
                        current = None;
                        stop_sound();
                    }
                }
            }
        }
        if current.as_ref().is_some_and(|c| c.over(shared)) {
            if matches!(current, Some(Current { kind: Playing::Sound { .. }, .. })) {
                stop_sound();
            }
            current = None;
            shared.set_level(SILENT_DB);
        }
        if current.is_none() {
            let next = match ready.take() {
                Some(made) => Some(made),
                None => queue.pop_front().and_then(|item| {
                    let generation = shared.generation();
                    let wav = make(&item, &mut health, on_event)?;
                    Some((item, wav, generation))
                }),
            };
            // A stop that came while it was made wins (over sentences).
            if let Some((item, wav, generation)) = next
                && (item.is_cue() || generation == shared.generation())
                && let Some(started) = start(
                    &wav,
                    item.device.as_deref(),
                    item.is_cue(),
                    shared,
                    &mut health,
                    on_event,
                )
            {
                current = Some(Current { generation, kind: started, cue: item.is_cue() });
                if let What::Speech { text, .. } = item.what {
                    on_event(SpeakerEvent::Started(text));
                }
            }
        } else if ready.is_none()
            && let Some(item) = queue.pop_front()
        {
            // The next sentence is made while this one plays.
            let generation = shared.generation();
            if let Some(wav) = make(&item, &mut health, on_event) {
                ready = Some((item, wav, generation));
            }
        }
        let busy = current.is_some() || ready.is_some() || !queue.is_empty();
        shared.busy.store(busy, Ordering::Release);
        if was_busy && !busy {
            shared.set_level(SILENT_DB);
            on_event(SpeakerEvent::Idle);
        }
        was_busy = busy;
    }
    stop_sound();
}

/// The sentence as a WAV, from Deepgram (falling back to Windows) or Windows.
fn make(item: &Item, health: &mut Health, on_event: &dyn Fn(SpeakerEvent)) -> Option<Vec<u8>> {
    let (text, voice) = match &item.what {
        What::Cue(wav) => return Some(wav.clone()),
        What::Speech { text, voice } => (text, voice),
    };
    let wav = match voice {
        // Every sentence would wait for the connection to time out.
        Voice::Deepgram { .. } if health.deepgram_down.is_some_and(|t| Instant::now() < t) => {
            synthesize(text)
        }
        Voice::Deepgram { key, voice } => match crate::deepgram::speak(key, voice, text) {
            Ok(wav) => {
                health.deepgram_down = None;
                Ok(wav)
            }
            Err(err) => {
                let told = health.deepgram_down.replace(Instant::now() + DEEPGRAM_RETRY);
                if told.is_none() {
                    on_event(SpeakerEvent::Error(format!(
                        "{err}. Using the Windows voice for now."
                    )));
                }
                synthesize(text)
            }
        },
        Voice::Windows => synthesize(text),
    };
    match wav {
        Ok(wav) => Some(wav),
        Err(err) => {
            on_event(SpeakerEvent::Error(err.to_string()));
            None
        }
    }
}

/// Starts playing `wav`: on the chosen device, else the default output
/// through cpal, else `PlaySound`. A `cue` is not faded by stops and does
/// not publish its level (the mic is not listened to while it plays).
fn start(
    wav: &[u8],
    device: Option<&str>,
    cue: bool,
    shared: &Arc<Shared>,
    health: &mut Health,
    on_event: &dyn Fn(SpeakerEvent),
) -> Option<Playing> {
    let Some(decoded) = crate::wav::decode(wav) else {
        on_event(SpeakerEvent::Error("The voice gave an unreadable sound.".into()));
        return None;
    };
    let generation = shared.generation();
    if let Some(name) = device {
        match open_stream(&decoded, Some(name), cue, shared.clone(), generation) {
            Ok((stream, ended, output)) => {
                health.missing_speaker = None;
                shared.set_output(Some(output));
                return Some(Playing::Stream { _stream: stream, ended });
            }
            Err(_) if health.missing_speaker.as_deref() != Some(name) => {
                let default = default_output_name().unwrap_or_else(|| "the default speaker".into());
                on_event(SpeakerEvent::Error(format!("Switched to {default}")));
                health.missing_speaker = Some(name.to_string());
            }
            Err(_) => {}
        }
    }
    if let Ok((stream, ended, output)) =
        open_stream(&decoded, None, cue, shared.clone(), generation)
    {
        shared.set_output(Some(output));
        return Some(Playing::Stream { _stream: stream, ended });
    }
    // The Windows default output, whatever it is right now.
    let seconds = decoded.samples.len() as f64
        / f64::from(decoded.channels.max(1))
        / f64::from(decoded.rate.max(1));
    shared.set_output(default_output_name());
    if !cue {
        shared.set_level(FALLBACK_DB);
    }
    let wav = wav.to_vec();
    if !bhippi_protocol::quiet() {
        play(&wav);
    }
    Some(Playing::Sound {
        _wav: wav,
        until: Instant::now() + Duration::from_secs_f64(seconds + 0.05),
    })
}
/// The default output device's name.
fn default_output_name() -> Option<String> {
    use cpal::traits::HostTrait;
    cpal::default_host().default_output_device().map(|d| crate::capture::device_name(&d))
}

/// Synthesises `text` to a WAV file in memory.
#[cfg(windows)]
pub fn synthesize(text: &str) -> Result<Vec<u8>, VoiceError> {
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;
    use windows::core::HSTRING;

    let fail = |e: windows::core::Error| VoiceError::Synthesis(e.message().to_string());
    let synth = SpeechSynthesizer::new().map_err(fail)?;
    let stream = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text)).map_err(fail)?;
    let stream = stream.join().map_err(fail)?;
    let size = stream.Size().map_err(fail)? as u32;
    let reader =
        DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(fail)?).map_err(fail)?;
    reader.LoadAsync(size).map_err(fail)?.join().map_err(fail)?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).map_err(fail)?;
    Ok(bytes)
}

#[cfg(not(windows))]
pub fn synthesize(_: &str) -> Result<Vec<u8>, VoiceError> {
    Err(VoiceError::Unavailable("Speech synthesis needs Windows.".into()))
}

type Opened = (cpal::Stream, Arc<AtomicBool>, String);

/// Opens an output stream playing `decoded` on the device called `name`
/// (the default output when `None`), shared mode, converted to the
/// device's rate and channels. The sound plays while the stream is kept;
/// the flag turns true when it has ended (or faded out after a stop).
fn open_stream(
    decoded: &crate::wav::Decoded,
    name: Option<&str>,
    cue: bool,
    shared: Arc<Shared>,
    generation: u64,
) -> Result<Opened, VoiceError> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let fail = |e: String| VoiceError::Synthesis(e);
    let host = cpal::default_host();
    let device = match name {
        Some(name) => {
            let devices: Vec<cpal::Device> =
                host.output_devices().map_err(|e| fail(e.to_string()))?.collect();
            let names: Vec<String> = devices.iter().map(crate::capture::device_name).collect();
            let ix = crate::capture::pick_device(&names, Some(name))
                .ok_or_else(|| fail(format!("The speaker \"{name}\" was not found.")))?;
            devices.into_iter().nth(ix).ok_or_else(|| fail("the speaker went away".into()))?
        }
        None => host.default_output_device().ok_or_else(|| fail("no speaker".into()))?,
    };
    let output = crate::capture::device_name(&device);
    let config = device.default_output_config().map_err(|e| fail(e.to_string()))?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let ended = Arc::new(AtomicBool::new(false));
    let mut source = Voiced::new(
        Playback::new(decoded, config.sample_rate, config.channels),
        config.sample_rate,
        shared,
        generation,
        ended.clone(),
    );
    source.cue = cue;
    let on_error = |err: cpal::Error| eprintln!("speaker: {err}");
    // A trial run is as long as a real one, and silent.
    let loud = if bhippi_protocol::quiet() { 0. } else { 1. };
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            config,
            move |out: &mut [f32], _: &cpal::OutputCallbackInfo| source.fill(out, |s| s * loud),
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            config,
            move |out: &mut [i16], _: &cpal::OutputCallbackInfo| {
                source.fill(out, |s| (s.clamp(-1., 1.) * loud * f32::from(i16::MAX)) as i16)
            },
            on_error,
            None,
        ),
        other => {
            return Err(fail(format!("the speaker's sample format {other} is not supported.")));
        }
    }
    .map_err(|e| fail(e.to_string()))?;
    stream.play().map_err(|e| fail(e.to_string()))?;
    Ok((stream, ended, output))
}

/// A sound as the audio callback plays it: its level is published for the
/// echo guard, and a stop (a newer generation) fades it out.
struct Voiced {
    playback: Playback,
    rate: u32,
    shared: Arc<Shared>,
    generation: u64,
    /// Device frames left in the fade, and its length, once stopping.
    fade: Option<(u32, u32)>,
    ended: Arc<AtomicBool>,
    /// A sound cue: plays to its end and publishes no level.
    cue: bool,
    /// Turning device-rate samples into the 16 kHz reference: the
    /// position in the current output sample, the sum and count so far.
    down: (f64, f32, u32),
    /// This callback's reference samples (kept to avoid allocating).
    scratch: Vec<f32>,
}

impl Voiced {
    fn new(
        playback: Playback,
        rate: u32,
        shared: Arc<Shared>,
        generation: u64,
        ended: Arc<AtomicBool>,
    ) -> Self {
        Self {
            playback,
            rate,
            shared,
            generation,
            fade: None,
            ended,
            cue: false,
            down: (0., 0., 0),
            scratch: Vec::with_capacity(4_096),
        }
    }

    fn fill<T: Copy>(&mut self, out: &mut [T], convert: impl Fn(f32) -> T) {
        if !self.cue && self.fade.is_none() && self.shared.generation() != self.generation {
            let ms = self.shared.fade_ms.load(Ordering::Acquire);
            let frames = (u64::from(ms) * u64::from(self.rate) / 1000) as u32;
            self.fade = Some((frames, frames.max(1)));
        }
        let (mut sum, mut count, mut over) = (0f32, 0u32, false);
        for frame in out.chunks_mut(self.playback.channels) {
            let mut sample = if over { None } else { self.playback.next_sample() };
            if let Some((left, total)) = &mut self.fade {
                if *left == 0 {
                    sample = None;
                } else {
                    sample = sample.map(|s| s * *left as f32 / *total as f32);
                    *left -= 1;
                }
            }
            let value = match sample {
                Some(s) => {
                    sum += s * s;
                    count += 1;
                    s
                }
                None => {
                    over = true;
                    0.
                }
            };
            frame.iter_mut().for_each(|s| *s = convert(value));
            if !self.cue {
                let (pos, sum, count) = &mut self.down;
                *sum += value;
                *count += 1;
                *pos += PLAYED_RATE / f64::from(self.rate.max(1));
                if *pos >= 1. {
                    // Slower devices than 16 kHz repeat the sample.
                    let average = *sum / *count as f32;
                    while *pos >= 1. {
                        *pos -= 1.;
                        self.scratch.push(average);
                    }
                    (*sum, *count) = (0., 0);
                }
            }
        }
        if !self.scratch.is_empty() {
            // Never wait in the audio callback: a busy reader skips a turn.
            if let Ok(mut ring) = self.shared.played.try_lock() {
                ring.extend(self.scratch.drain(..));
                if ring.len() > 2 * PLAYED_KEEP {
                    let extra = ring.len() - PLAYED_KEEP;
                    ring.drain(..extra);
                }
            } else if self.scratch.len() > 4_096 {
                self.scratch.clear();
            }
        }
        if !self.cue && !self.ended.load(Ordering::Relaxed) {
            let db = if count == 0 {
                SILENT_DB
            } else {
                crate::vad::db_from_rms((sum / count as f32).sqrt())
            };
            self.shared.set_level(db);
        }
        if over {
            self.ended.store(true, Ordering::Release);
        }
    }
}

/// A decoded sound turned into a device's rate and channel count as it is
/// read (linear interpolation; mono copied to every channel, other layouts
/// mixed down first), then silence.
pub(crate) struct Playback {
    mono: Vec<f32>,
    /// Source samples per device frame.
    step: f64,
    pos: f64,
    channels: usize,
}

impl Playback {
    pub(crate) fn new(decoded: &crate::wav::Decoded, rate: u32, channels: u16) -> Self {
        let source_channels = usize::from(decoded.channels.max(1));
        let mono = decoded
            .samples
            .chunks(source_channels)
            .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32)
            .collect();
        Self {
            mono,
            step: f64::from(decoded.rate.max(1)) / f64::from(rate.max(1)),
            pos: 0.,
            channels: usize::from(channels.max(1)),
        }
    }

    /// The next device frame's sample, or `None` once the sound has ended.
    fn next_sample(&mut self) -> Option<f32> {
        let i = self.pos as usize;
        let a = *self.mono.get(i)?;
        let b = self.mono.get(i + 1).copied().unwrap_or(a);
        let t = (self.pos - i as f64) as f32;
        self.pos += self.step;
        Some(a + (b - a) * t)
    }

    /// Fills an interleaved output buffer.
    #[cfg(test)]
    pub(crate) fn fill<T: Copy>(&mut self, out: &mut [T], convert: impl Fn(f32) -> T) {
        for frame in out.chunks_mut(self.channels) {
            let sample = convert(self.next_sample().unwrap_or(0.));
            frame.iter_mut().for_each(|s| *s = sample);
        }
    }
}

#[cfg(windows)]
fn play(wav: &[u8]) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    use windows::core::PCWSTR;
    // SAFETY: SND_MEMORY reads the WAV from this buffer, which the caller
    // keeps alive until the sound is stopped or replaced.
    unsafe {
        let _ =
            PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(windows)]
fn stop_sound() {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_FLAGS};
    use windows::core::PCWSTR;
    // SAFETY: a null sound stops whatever this process is playing.
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
}

#[cfg(not(windows))]
fn play(_: &[u8]) {}

#[cfg(not(windows))]
fn stop_sound() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_read_as_plain_words() {
        let reply = "## Done\n\nI created **Atlas** and started a [Codex chat](bhippi://chat/1).\n\n```rust\nfn main() {}\n```\n- `cargo build` passes";
        assert_eq!(
            speakable(reply, 500),
            "Done I created Atlas and started a Codex chat. cargo build passes"
        );
    }

    #[test]
    fn playback_follows_the_device_rate_and_channels() {
        let decoded =
            crate::wav::Decoded { samples: vec![0., 1., 0., -1.], rate: 24_000, channels: 1 };
        // 48 kHz stereo: every source sample becomes two frames, each on both channels.
        let mut playback = Playback::new(&decoded, 48_000, 2);
        let mut out = vec![9f32; 20];
        playback.fill(&mut out, |s| s);
        assert_eq!(&out[..4], [0., 0., 0.5, 0.5]);
        assert_eq!(&out[4..8], [1., 1., 0.5, 0.5]);
        // After the sound: silence.
        assert!(out[16..].iter().all(|s| *s == 0.));
        let stereo = crate::wav::Decoded { samples: vec![1., 0.], rate: 8_000, channels: 2 };
        let mut down = Playback::new(&stereo, 8_000, 1);
        let mut one = [0i16; 2];
        down.fill(&mut one, |s| (s * 100.) as i16);
        assert_eq!(one, [50, 0]);
    }

    #[test]
    fn the_callback_publishes_its_level_and_fades_on_stop() {
        let decoded = crate::wav::Decoded { samples: vec![0.5; 1000], rate: 1000, channels: 1 };
        let shared = Arc::new(Shared::new());
        let ended = Arc::new(AtomicBool::new(false));
        let mut voiced =
            Voiced::new(Playback::new(&decoded, 1000, 1), 1000, shared.clone(), 0, ended.clone());
        let mut out = [0f32; 10];
        voiced.fill(&mut out, |s| s);
        assert!(out.iter().all(|s| *s == 0.5));
        let db = f32::from_bits(shared.level.load(Ordering::Relaxed));
        assert!((db - -6.02).abs() < 0.1, "{db}");
        // A stop with a 4 ms fade (4 frames at 1 kHz): it ramps down, then ends.
        shared.fade_ms.store(4, Ordering::Release);
        shared.generation.fetch_add(1, Ordering::AcqRel);
        voiced.fill(&mut out, |s| s);
        assert_eq!(&out[..5], [0.5, 0.375, 0.25, 0.125, 0.]);
        assert!(ended.load(Ordering::Acquire));
        // The end of the sound ends it too.
        let ended = Arc::new(AtomicBool::new(false));
        let short = crate::wav::Decoded { samples: vec![0.1; 3], rate: 1000, channels: 1 };
        let mut voiced = Voiced::new(
            Playback::new(&short, 1000, 2),
            1000,
            Arc::new(Shared::new()),
            0,
            ended.clone(),
        );
        let mut stereo = [1f32; 8];
        voiced.fill(&mut stereo, |s| s);
        assert_eq!(stereo, [0.1, 0.1, 0.1, 0.1, 0.1, 0.1, 0., 0.]);
        assert!(ended.load(Ordering::Acquire));
    }

    #[test]
    fn what_is_played_is_kept_at_16_khz_for_the_echo_canceller() {
        let decoded = crate::wav::Decoded { samples: vec![0.25; 4_800], rate: 48_000, channels: 1 };
        let shared = Arc::new(Shared::new());
        let ended = Arc::new(AtomicBool::new(false));
        let mut voiced =
            Voiced::new(Playback::new(&decoded, 48_000, 2), 48_000, shared.clone(), 0, ended);
        let mut out = vec![0f32; 960 * 2];
        voiced.fill(&mut out, |s| s);
        let ring = shared.played.lock().unwrap();
        assert_eq!(ring.len(), 320, "20 ms at 48 kHz is 320 samples at 16 kHz");
        assert!(ring.iter().all(|s| (s - 0.25).abs() < 1e-6));
    }

    #[test]
    fn a_cue_plays_through_a_stop_and_publishes_no_level() {
        let decoded = crate::wav::Decoded { samples: vec![0.5; 20], rate: 1000, channels: 1 };
        let shared = Arc::new(Shared::new());
        let ended = Arc::new(AtomicBool::new(false));
        let mut cue =
            Voiced::new(Playback::new(&decoded, 1000, 1), 1000, shared.clone(), 0, ended.clone());
        cue.cue = true;
        shared.fade_ms.store(4, Ordering::Release);
        shared.generation.fetch_add(1, Ordering::AcqRel);
        let mut out = [0f32; 10];
        cue.fill(&mut out, |s| s);
        assert!(out.iter().all(|s| *s == 0.5), "not faded: {out:?}");
        assert_eq!(f32::from_bits(shared.level.load(Ordering::Relaxed)), SILENT_DB);
        cue.fill(&mut out, |s| s);
        cue.fill(&mut out, |s| s);
        assert!(ended.load(Ordering::Acquire), "ends at its own end");
        // In the queue a stop keeps cues and drops sentences.
        let speech =
            Item { what: What::Speech { text: "Hi.".into(), voice: Voice::Windows }, device: None };
        let chime = Item { what: What::Cue(vec![1, 2]), device: None };
        let mut queue: VecDeque<Item> = [speech, chime].into();
        queue.retain(Item::is_cue);
        assert_eq!(queue.len(), 1);
        assert!(queue[0].is_cue());
    }

    #[test]
    fn long_replies_stop_at_a_sentence() {
        let reply = "First sentence here. Second sentence is longer than the first one. Third.";
        assert_eq!(speakable(reply, 40), "First sentence here.");
        assert_eq!(speakable("no sentence end at all in this text", 10), "no sentenc…");
    }

    /// Needs Windows voices; no sound is played.
    #[cfg(windows)]
    #[test]
    #[ignore = "uses the installed Windows voices"]
    fn synthesis_makes_a_wav() {
        crate::windows_stt::init_com();
        let wav = synthesize("Hello from Bhippi.").unwrap();
        let decoded = crate::wav::decode(&wav).expect("16-bit PCM WAV");
        assert!(decoded.samples.len() > decoded.rate as usize / 2);
    }
}
