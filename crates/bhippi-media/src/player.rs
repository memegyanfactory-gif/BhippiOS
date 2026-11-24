//! `VideoPlayer`: background decoding with a small read-ahead queue and a one-slot mailbox.
//!
//! Two threads per player:
//! * **decode** (owns COM/MF and the source reader): decodes frames, applies the fps cap, and
//!   pushes them into a bounded queue (~250 ms deep). It blocks when the queue is full, so it
//!   never runs further ahead than that. At end of stream it seeks back to the start; the
//!   decoder needs ~150 ms to restart after that seek, which the queue hides.
//! * **presenter**: pops frames, waits for each frame's deadline, drops frames that are
//!   hopelessly late, and publishes the frame into a single-slot mailbox (replacing an unseen
//!   one) and fires the "new frame" callback.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::error::MediaError;
#[cfg(windows)]
use crate::mf::{MfRuntime, ReadOutcome, Reader};
use crate::pacing::{Decision, FpsCap, Pacer};

/// How the decoder should run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DecodeMode {
    /// Try GPU decode + GPU scaling (D3D11 / DXVA); fall back to software if that fails.
    #[default]
    Auto,
    /// GPU only; fail to open if a D3D11 video device cannot be used.
    Hardware,
    /// CPU decode and CPU colour conversion/scaling (for comparison and as a fallback).
    Software,
}

/// Static facts about the opened file.
#[derive(Clone, Debug)]
pub struct VideoInfo {
    /// Coded size of the video stream, in pixels.
    pub source_size: (u32, u32),
    /// Nominal frame rate (frames per second), if the file declares one.
    pub frame_rate: Option<f64>,
    /// Duration of the file, if the container declares it (fragmented MP4s often don't).
    pub duration: Option<Duration>,
    /// True when decoding and scaling run on the GPU (D3D11 device manager attached).
    pub hardware: bool,
    /// Codec FourCC of the compressed stream, e.g. "H264".
    pub codec: String,
}

/// Playback options. `Default` = hardware if available, 30 fps cap, looping.
#[derive(Clone, Debug)]
pub struct PlayerOptions {
    /// Upper bound on frames handed to the UI per second (0 = file rate, uncapped).
    pub max_fps: u32,
    /// Hardware/software decode selection.
    pub decode_mode: DecodeMode,
    /// Seek back to the start at end of stream (wallpapers always loop).
    pub looping: bool,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self { max_fps: 30, decode_mode: DecodeMode::Auto, looping: true }
    }
}

/// A decoded frame ready to upload: tightly packed BGRA (GPUI's `RenderImage` byte order),
/// top-down, alpha 255, `width * height * 4` bytes.
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
    /// Presentation time, monotonic across loops.
    pub pts: Duration,
    /// Increments by one for every frame published.
    pub sequence: u64,
}

impl std::fmt::Debug for VideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("pts", &self.pts)
            .field("sequence", &self.sequence)
            .finish()
    }
}

/// Counters since `open` (or the last [`VideoPlayer::reset_stats`]).
#[derive(Clone, Debug, Default)]
pub struct PlaybackStats {
    /// Frames that came out of the decoder.
    pub decoded: u64,
    /// Frames put in the mailbox for the UI.
    pub published: u64,
    /// Frames the UI actually took.
    pub taken: u64,
    /// Too late to show (decoder could not keep up).
    pub dropped_late: u64,
    /// Published but replaced before the UI took them (UI could not keep up).
    pub superseded: u64,
    /// Skipped on purpose to honour `max_fps` (not a failure).
    pub skipped_for_cap: u64,
    /// Times the file looped.
    pub loops: u64,
    /// Mean and 95th-percentile time to decode + copy one frame.
    pub decode_avg: Duration,
    pub decode_p95: Duration,
    /// Largest gap between two consecutive published frames (a stall at the loop point
    /// would show here).
    pub max_publish_gap: Duration,
}

/// Plays one video file on background threads. All methods take `&self`; the type is
/// `Send + Sync`. Dropping it stops and joins both threads; every COM/D3D object is released
/// on the thread that created it before COM/MF are shut down there.
pub struct VideoPlayer {
    shared: Arc<Shared>,
    decode_thread: Option<JoinHandle<()>>,
    present_thread: Option<JoinHandle<()>>,
    info: VideoInfo,
    path: PathBuf,
}

type Callback = Arc<dyn Fn() + Send + Sync>;

/// A decoded frame waiting for its presentation time.
struct Queued {
    width: u32,
    height: u32,
    data: Vec<u8>,
    pts: Duration,
}

#[derive(Default)]
struct State {
    paused: bool,
    stop: bool,
    /// Set by `resume`; the presenter re-anchors its clock.
    resumed: bool,
    pending_target: Option<(u32, u32)>,
    queue: VecDeque<Queued>,
    /// Decoder finished (error, or end of a non-looping file).
    decoder_done: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    queue_depth: usize,
    slot: Mutex<Option<VideoFrame>>,
    callback: Mutex<Option<Callback>>,
    error: Mutex<Option<MediaError>>,
    output_size: Mutex<(u32, u32)>,
    counters: Counters,
    decode_times_us: Mutex<VecDeque<u32>>,
}

#[derive(Default)]
struct Counters {
    decoded: AtomicU64,
    published: AtomicU64,
    taken: AtomicU64,
    dropped_late: AtomicU64,
    superseded: AtomicU64,
    skipped_for_cap: AtomicU64,
    loops: AtomicU64,
    max_gap_us: AtomicU64,
}

/// Keep at most this many decode timings (a ring; plenty for percentiles).
const MAX_TIMINGS: usize = 8192;
/// How much decoded video to keep ready, to hide decoder restarts at the loop point.
const READ_AHEAD: Duration = Duration::from_millis(250);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only means another thread panicked mid-update of plain data; keep going.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Frames of read-ahead for a stream shown every `shown_interval`: ~250 ms, 3..=12 frames.
pub(crate) fn queue_depth_for(shown_interval: Duration) -> usize {
    if shown_interval.is_zero() {
        return 3;
    }
    let n = (READ_AHEAD.as_secs_f64() / shown_interval.as_secs_f64()).ceil() as usize;
    n.clamp(3, 12)
}

impl VideoPlayer {
    /// Open `path` and start decoding frames sized to cover `target_size` (device pixels).
    /// Blocks until the file is open (typically tens of ms) so errors are returned here.
    pub fn open(path: impl AsRef<Path>, target_size: (u32, u32)) -> Result<Self, MediaError> {
        Self::open_with(path, target_size, PlayerOptions::default())
    }

    /// [`open`](Self::open) with explicit options.
    pub fn open_with(
        path: impl AsRef<Path>,
        target_size: (u32, u32),
        options: PlayerOptions,
    ) -> Result<Self, MediaError> {
        let path = path.as_ref().to_path_buf();
        crate::error::check_file(&path)?;
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let thread_path = path.clone();
        let thread_options = options.clone();
        // The decode thread opens the file, reports back, then waits for `Shared`.
        let (shared_tx, shared_rx) = std::sync::mpsc::sync_channel::<Arc<Shared>>(1);
        let decode_thread = std::thread::Builder::new()
            .name("bhippi-video-decode".into())
            .spawn(move || {
                decode_thread(thread_path, target_size, thread_options, ready_tx, shared_rx)
            })
            .map_err(|source| MediaError::Io { path: path.clone(), source })?;
        let (info, output_size) = match ready_rx.recv() {
            Ok(Ok(v)) => v,
            Ok(Err(err)) => {
                let _ = decode_thread.join();
                return Err(err);
            }
            Err(_) => {
                let _ = decode_thread.join();
                return Err(MediaError::ThreadGone);
            }
        };

        let cap = FpsCap::new(options.max_fps);
        let file_interval = info
            .frame_rate
            .filter(|r| *r > 0.0)
            .map(|r| Duration::from_secs_f64(1.0 / r))
            .unwrap_or(Duration::from_millis(33));
        let shown_interval = file_interval.max(cap.min_interval());
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            queue_depth: queue_depth_for(shown_interval),
            slot: Mutex::new(None),
            callback: Mutex::new(None),
            error: Mutex::new(None),
            output_size: Mutex::new(output_size),
            counters: Counters::default(),
            decode_times_us: Mutex::new(VecDeque::with_capacity(1024)),
        });

        let present_shared = shared.clone();
        let present_thread = std::thread::Builder::new()
            .name("bhippi-video-present".into())
            .spawn(move || present_loop(&present_shared, shown_interval));
        let present_thread = match present_thread {
            Ok(t) => t,
            Err(source) => {
                // Dropping `shared_tx` makes the decode thread exit.
                drop(shared_tx);
                let _ = decode_thread.join();
                return Err(MediaError::Io { path, source });
            }
        };
        if shared_tx.send(shared.clone()).is_err() {
            lock(&shared.state).stop = true;
            shared.wake.notify_all();
            let _ = present_thread.join();
            let _ = decode_thread.join();
            return Err(MediaError::ThreadGone);
        }
        Ok(Self {
            shared,
            decode_thread: Some(decode_thread),
            present_thread: Some(present_thread),
            info,
            path,
        })
    }

    /// File facts (source size, frame rate, duration, whether decode is on the GPU).
    pub fn info(&self) -> &VideoInfo {
        &self.info
    }

    /// The file being played.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Current decoded frame size (the cover size for the last requested target).
    pub fn output_size(&self) -> (u32, u32) {
        *lock(&self.shared.output_size)
    }

    /// Ask for frames sized to cover `size` (device pixels). Applied by the decode thread
    /// before its next frame; a no-op if the resulting decode size is unchanged. Frames
    /// already queued at the old size are still shown (cover fit makes that invisible).
    pub fn set_target_size(&self, size: (u32, u32)) {
        lock(&self.shared.state).pending_target = Some(size);
        self.shared.wake.notify_all();
    }

    /// Stop decoding and presenting. Both threads sleep on a condvar: no CPU/GPU work.
    pub fn pause(&self) {
        lock(&self.shared.state).paused = true;
        self.shared.wake.notify_all();
    }

    /// Continue from where it paused (the clock restarts from the next queued frame).
    pub fn resume(&self) {
        let mut s = lock(&self.shared.state);
        if s.paused {
            s.paused = false;
            s.resumed = true;
        }
        drop(s);
        self.shared.wake.notify_all();
    }

    pub fn is_paused(&self) -> bool {
        lock(&self.shared.state).paused
    }

    /// Take the newest frame if one arrived since the last call (ownership moves to the caller,
    /// so no copy). Older unseen frames were already dropped.
    pub fn take_latest_frame(&self) -> Option<VideoFrame> {
        let frame = lock(&self.shared.slot).take();
        if frame.is_some() {
            self.shared.counters.taken.fetch_add(1, Ordering::Relaxed);
        }
        frame
    }

    /// Call `f` (on the presenter/decode thread) whenever a new frame is published or the
    /// decoder fails. Keep it cheap and non-blocking, e.g. a `try_send` on a bounded channel.
    pub fn set_frame_callback(&self, f: impl Fn() + Send + Sync + 'static) {
        *lock(&self.shared.callback) = Some(Arc::new(f));
    }

    /// The decode error that stopped playback, if any (taken once).
    pub fn take_error(&self) -> Option<MediaError> {
        lock(&self.shared.error).take()
    }

    /// True while the decode thread is alive (false after a fatal decode error).
    pub fn is_running(&self) -> bool {
        self.decode_thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    pub fn stats(&self) -> PlaybackStats {
        let c = &self.shared.counters;
        let mut times: Vec<u32> = lock(&self.shared.decode_times_us).iter().copied().collect();
        let (avg, p95) = summarize_us(&mut times);
        PlaybackStats {
            decoded: c.decoded.load(Ordering::Relaxed),
            published: c.published.load(Ordering::Relaxed),
            taken: c.taken.load(Ordering::Relaxed),
            dropped_late: c.dropped_late.load(Ordering::Relaxed),
            superseded: c.superseded.load(Ordering::Relaxed),
            skipped_for_cap: c.skipped_for_cap.load(Ordering::Relaxed),
            loops: c.loops.load(Ordering::Relaxed),
            decode_avg: avg,
            decode_p95: p95,
            max_publish_gap: Duration::from_micros(c.max_gap_us.load(Ordering::Relaxed)),
        }
    }

    /// Reset counters and timings (e.g. after warm-up in a benchmark).
    pub fn reset_stats(&self) {
        let c = &self.shared.counters;
        for a in [
            &c.decoded,
            &c.published,
            &c.taken,
            &c.dropped_late,
            &c.superseded,
            &c.skipped_for_cap,
            &c.loops,
            &c.max_gap_us,
        ] {
            a.store(0, Ordering::Relaxed);
        }
        lock(&self.shared.decode_times_us).clear();
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        lock(&self.shared.state).stop = true;
        self.shared.wake.notify_all();
        for thread in [self.present_thread.take(), self.decode_thread.take()].into_iter().flatten()
        {
            let _ = thread.join();
        }
    }
}

/// (mean, p95) of microsecond samples. Sorts in place.
pub(crate) fn summarize_us(samples: &mut [u32]) -> (Duration, Duration) {
    if samples.is_empty() {
        return (Duration::ZERO, Duration::ZERO);
    }
    let sum: u64 = samples.iter().map(|&v| u64::from(v)).sum();
    samples.sort_unstable();
    let idx = ((samples.len() as f64 * 0.95).ceil() as usize).clamp(1, samples.len()) - 1;
    (
        Duration::from_micros(sum / samples.len() as u64),
        Duration::from_micros(u64::from(samples[idx])),
    )
}

impl Shared {
    fn notify_callback(&self) {
        let cb = lock(&self.callback).clone();
        if let Some(cb) = cb {
            cb();
        }
    }

    fn record_decode_time(&self, d: Duration) {
        let mut t = lock(&self.decode_times_us);
        if t.len() >= MAX_TIMINGS {
            t.pop_front();
        }
        t.push_back(u32::try_from(d.as_micros()).unwrap_or(u32::MAX));
    }

    fn publish(&self, frame: VideoFrame) {
        let replaced = lock(&self.slot).replace(frame).is_some();
        if replaced {
            self.counters.superseded.fetch_add(1, Ordering::Relaxed);
        }
        self.counters.published.fetch_add(1, Ordering::Relaxed);
        self.notify_callback();
    }

    /// Mark the decoder finished; with an error, record it and wake the UI.
    fn decoder_finished(&self, err: Option<MediaError>) {
        lock(&self.state).decoder_done = true;
        self.wake.notify_all();
        if let Some(err) = err {
            *lock(&self.error) = Some(err);
            self.notify_callback();
        }
    }
}

/// Presenter: pop, pace, publish. Exits on stop, or when the decoder is done and drained.
fn present_loop(shared: &Shared, shown_interval: Duration) {
    let mut pacer = Pacer::new(shown_interval);
    let mut sequence = 0u64;
    let mut last_publish: Option<Instant> = None;
    let c = &shared.counters;
    loop {
        let frame = {
            let mut s = lock(&shared.state);
            loop {
                if s.stop {
                    return;
                }
                if std::mem::take(&mut s.resumed) {
                    pacer.reset();
                    last_publish = None;
                }
                if !s.paused {
                    if let Some(f) = s.queue.pop_front() {
                        break f;
                    }
                    if s.decoder_done {
                        return;
                    }
                }
                s = shared.wake.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
        };
        // Space freed for the decoder.
        shared.wake.notify_all();

        match pacer.decide(frame.pts, Instant::now()) {
            Decision::DropLate => {
                c.dropped_late.fetch_add(1, Ordering::Relaxed);
            }
            Decision::ShowAt(at) => {
                // Sleep until the deadline in short slices, checking for stop. `thread::sleep`
                // uses a high-resolution waitable timer on Windows (~1 ms accuracy), whereas a
                // condvar timeout rounds to the 15.6 ms system tick and would add jitter.
                loop {
                    if lock(&shared.state).stop {
                        return;
                    }
                    let now = Instant::now();
                    if now >= at {
                        break;
                    }
                    std::thread::sleep((at - now).min(Duration::from_millis(8)));
                }
                let now = Instant::now();
                if let Some(prev) = last_publish {
                    let gap = u64::try_from((now - prev).as_micros()).unwrap_or(u64::MAX);
                    c.max_gap_us.fetch_max(gap, Ordering::Relaxed);
                }
                last_publish = Some(now);
                sequence += 1;
                shared.publish(VideoFrame {
                    width: frame.width,
                    height: frame.height,
                    data: frame.data,
                    pts: frame.pts,
                    sequence,
                });
            }
        }
    }
}

type Ready = Result<(VideoInfo, (u32, u32)), MediaError>;

#[cfg(not(windows))]
fn decode_thread(
    _path: PathBuf,
    _target: (u32, u32),
    _options: PlayerOptions,
    ready: std::sync::mpsc::SyncSender<Ready>,
    _shared: std::sync::mpsc::Receiver<Arc<Shared>>,
) {
    let _ = ready.send(Err(MediaError::PlatformUnsupported));
}

#[cfg(windows)]
fn decode_thread(
    path: PathBuf,
    target: (u32, u32),
    options: PlayerOptions,
    ready: std::sync::mpsc::SyncSender<Ready>,
    shared: std::sync::mpsc::Receiver<Arc<Shared>>,
) {
    // Declared first so it drops last, after the reader and its D3D device.
    let _runtime = match MfRuntime::init() {
        Ok(rt) => rt,
        Err(err) => {
            let _ = ready.send(Err(err));
            return;
        }
    };
    let mut reader = match Reader::open(&path, target, options.decode_mode) {
        Ok(r) => r,
        Err(err) => {
            let _ = ready.send(Err(err));
            return;
        }
    };
    if ready.send(Ok((reader.info.clone(), reader.output_size()))).is_err() {
        return;
    }
    drop(ready);
    let Ok(shared) = shared.recv() else {
        return;
    };
    let result = decode_loop(&mut reader, &options, &shared);
    shared.decoder_finished(result.err());
}

#[cfg(windows)]
fn decode_loop(
    reader: &mut Reader,
    options: &PlayerOptions,
    shared: &Shared,
) -> Result<(), MediaError> {
    let frame_interval = reader
        .info
        .frame_rate
        .filter(|r| *r > 0.0)
        .map(|r| Duration::from_secs_f64(1.0 / r))
        .unwrap_or(Duration::from_millis(33));
    let mut cap = FpsCap::new(options.max_fps);
    // Output pts = file pts + loop_offset, so time never goes backwards across loops.
    let mut loop_offset = Duration::ZERO;
    let mut first_pts: Option<Duration> = None;
    let mut last_pts = Duration::ZERO;
    let c = &shared.counters;

    loop {
        // Wait for: stop, a resize, or (not paused and room in the queue).
        let target = {
            let mut s = lock(&shared.state);
            loop {
                if s.stop {
                    return Ok(());
                }
                if s.pending_target.is_some() || (!s.paused && s.queue.len() < shared.queue_depth) {
                    break;
                }
                s = shared.wake.wait(s).unwrap_or_else(PoisonError::into_inner);
            }
            s.pending_target.take()
        };
        if let Some(target) = target {
            reader.set_target(target)?;
            *lock(&shared.output_size) = reader.output_size();
            continue;
        }

        let started = Instant::now();
        match reader.read_frame()? {
            ReadOutcome::NoSample => {}
            ReadOutcome::EndOfStream => {
                if !options.looping {
                    return Ok(());
                }
                reader.seek_to(Duration::ZERO)?;
                let start = first_pts.unwrap_or(Duration::ZERO);
                loop_offset += (last_pts + frame_interval).saturating_sub(start);
                c.loops.fetch_add(1, Ordering::Relaxed);
            }
            ReadOutcome::Frame(raw) => {
                shared.record_decode_time(started.elapsed());
                c.decoded.fetch_add(1, Ordering::Relaxed);
                let first = *first_pts.get_or_insert(raw.pts);
                last_pts = raw.pts.max(first);
                let pts = loop_offset + raw.pts;
                if !cap.admit(pts) {
                    c.skipped_for_cap.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                lock(&shared.state).queue.push_back(Queued {
                    width: raw.width,
                    height: raw.height,
                    data: raw.data,
                    pts,
                });
                shared.wake.notify_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_empty_and_values() {
        assert_eq!(summarize_us(&mut []), (Duration::ZERO, Duration::ZERO));
        let mut v: Vec<u32> = (1..=100).collect();
        let (avg, p95) = summarize_us(&mut v);
        assert_eq!(avg, Duration::from_micros(50));
        assert_eq!(p95, Duration::from_micros(95));
    }

    #[test]
    fn queue_depth_is_about_quarter_second() {
        assert_eq!(queue_depth_for(Duration::from_nanos(33_333_333)), 8);
        assert_eq!(queue_depth_for(Duration::from_nanos(16_666_667)), 12);
        assert_eq!(queue_depth_for(Duration::from_millis(200)), 3);
        assert_eq!(queue_depth_for(Duration::ZERO), 3);
    }

    #[test]
    fn open_missing_file_is_typed_error() {
        let err = VideoPlayer::open("Z:/nope/missing.mp4", (1920, 1080))
            .err()
            .map(|e| matches!(e, MediaError::NotFound(_)));
        assert_eq!(err, Some(true));
    }

    #[cfg(windows)]
    #[test]
    fn open_non_video_is_unsupported_not_panic() {
        let dir = std::env::temp_dir().join("bhippi-media-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("not-a-video.mp4");
        std::fs::write(&path, b"this is definitely not an mp4 file").unwrap();
        let result = VideoPlayer::open(&path, (640, 360));
        assert!(
            matches!(result, Err(MediaError::Unsupported { .. } | MediaError::Decoder { .. })),
            "{:?}",
            result.err()
        );
    }
}
