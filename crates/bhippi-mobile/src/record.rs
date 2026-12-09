//! Recording the screen to a file. Any engine can be recorded as an
//! animated GIF made from the pictures the pane is shown; a real Android
//! system records itself as a video ([`AndroidRecording`]), which is
//! smaller and sharper.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, RgbaImage};

use crate::{Adb, Frame};

/// The widest a recorded GIF is: GIFs grow fast with size.
const GIF_WIDTH: u32 = 420;
/// Pictures closer together than this are skipped (about 12 a second).
const GIF_GAP: Duration = Duration::from_millis(80);

/// A GIF being written as frames arrive.
pub struct GifRecording {
    path: PathBuf,
    started: Instant,
    last: Instant,
    frames: Option<SyncSender<(RgbaImage, Duration)>>,
    writer: Option<JoinHandle<Result<(), String>>>,
}

impl GifRecording {
    pub fn start(path: &Path) -> Result<Self, String> {
        let file = File::create(path).map_err(|e| format!("Could not write the recording: {e}"))?;
        // A few frames may wait; more than that are dropped, not queued,
        // so recording never holds up the screen.
        let (frames, inbox) = sync_channel::<(RgbaImage, Duration)>(4);
        let writer = std::thread::Builder::new()
            .name("bhippi-mobile-gif".into())
            .spawn(move || {
                let mut encoder = GifEncoder::new_with_speed(BufWriter::new(file), 20);
                encoder.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
                for (picture, shown) in inbox {
                    let frame = image::Frame::from_parts(
                        picture,
                        0,
                        0,
                        Delay::from_saturating_duration(shown),
                    );
                    encoder.encode_frame(frame).map_err(|e| e.to_string())?;
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        let now = Instant::now();
        Ok(Self {
            path: path.to_path_buf(),
            started: now,
            last: now - GIF_GAP,
            frames: Some(frames),
            writer: Some(writer),
        })
    }

    /// Adds the picture now on screen.
    pub fn push(&mut self, frame: &Frame) {
        let now = Instant::now();
        let since = now.duration_since(self.last);
        if since < GIF_GAP {
            return;
        }
        let Some(frames) = &self.frames else { return };
        let mut rgba = frame.bgra.clone();
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let Some(picture) = RgbaImage::from_raw(frame.width, frame.height, rgba) else { return };
        let picture = if frame.width > GIF_WIDTH {
            let height = (frame.height as f32 * GIF_WIDTH as f32 / frame.width as f32) as u32;
            image::imageops::resize(
                &picture,
                GIF_WIDTH,
                height.max(1),
                image::imageops::FilterType::Triangle,
            )
        } else {
            picture
        };
        // How long the picture before this one was on screen.
        if frames.try_send((picture, since.min(Duration::from_secs(2)))).is_ok() {
            self.last = now;
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Finishes the file and says where it is.
    pub fn finish(mut self) -> Result<PathBuf, String> {
        self.frames = None;
        match self.writer.take().map(JoinHandle::join) {
            Some(Ok(Ok(()))) => Ok(self.path.clone()),
            Some(Ok(Err(why))) => Err(format!("The recording could not be written: {why}")),
            _ => Err("The recording could not be written.".into()),
        }
    }
}

/// Where the phone keeps the video while it records.
const REMOTE: &str = "/sdcard/bhippi-recording.mp4";

/// Android recording its own screen to a video file.
pub struct AndroidRecording {
    adb: Adb,
    path: PathBuf,
    started: Instant,
}

impl AndroidRecording {
    /// Starts the phone's own recorder, left running on the phone (it
    /// stops by itself after three minutes, the most Android allows).
    pub fn start(adb: Adb, path: &Path) -> Result<Self, String> {
        let command = format!("nohup screenrecord --bit-rate 6000000 {REMOTE} >/dev/null 2>&1 &");
        adb.run(&["shell", &command], Duration::from_secs(15))
            .map_err(|why| format!("Could not start recording: {why}"))?;
        Ok(Self { adb, path: path.to_path_buf(), started: Instant::now() })
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Stops the recorder the way it expects (so the file is closed
    /// properly), then copies the video to this PC.
    pub fn finish(self) -> Result<PathBuf, String> {
        let quick = Duration::from_secs(15);
        let _ = self.adb.run(&["shell", "pkill -2 screenrecord"], quick);
        // It is done when it is gone.
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            let running = self.adb.run(&["shell", "pidof screenrecord"], quick);
            if running.map_or(true, |pids| pids.trim().is_empty()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_millis(300));
        let local = self.path.to_string_lossy().into_owned();
        self.adb
            .run(&["pull", REMOTE, &local], Duration::from_secs(120))
            .map_err(|why| format!("The video could not be copied from the phone: {why}"))?;
        let _ = self.adb.run(&["shell", &format!("rm {REMOTE}")], quick);
        Ok(self.path.clone())
    }
}

/// A recording of either kind.
pub enum Recording {
    Gif(GifRecording),
    Android(AndroidRecording),
}

impl Recording {
    pub fn elapsed(&self) -> Duration {
        match self {
            Self::Gif(recording) => recording.elapsed(),
            Self::Android(recording) => recording.elapsed(),
        }
    }

    /// Adds a picture (only a GIF is made from pictures).
    pub fn push(&mut self, frame: &Frame) {
        if let Self::Gif(recording) = self {
            recording.push(frame);
        }
    }

    pub fn finish(self) -> Result<PathBuf, String> {
        match self {
            Self::Gif(recording) => recording.finish(),
            Self::Android(recording) => recording.finish(),
        }
    }
}
