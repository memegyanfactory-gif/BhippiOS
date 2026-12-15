//! The microphone, through `cpal` (WASAPI on Windows, shared mode, so
//! other apps keep using it too). Audio arrives on cpal's thread, is turned
//! into 16 kHz mono and handed over in [`FRAME`]-sized chunks.
//!
//! Stream errors are sorted by [`classify`]: a buffer under/overrun is a
//! glitch (logged at most once a minute, the stream keeps running); a lost
//! device or an invalidated stream (the Windows default changed: earphones
//! plugged in, a headset connected) reopens the mic; anything else stops it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, SampleFormat, SizedSample};

use crate::resample::Resampler;
use crate::{FRAME, VoiceError};

/// What a stream error means for the mic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicProblem {
    /// A glitch (a buffer under/overrun, a route change cpal handled):
    /// the stream keeps running and the user is not told.
    Glitch,
    /// The device went away or the stream must be rebuilt (the Windows
    /// default moved): reopen, on the default if the device is gone.
    Reopen,
    /// Anything else: the mic stops and the user is told.
    Fatal,
}

/// Sorts a cpal stream error.
pub fn classify(kind: ErrorKind) -> MicProblem {
    match kind {
        ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {
            MicProblem::Glitch
        }
        ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated | ErrorKind::DeviceBusy => {
            MicProblem::Reopen
        }
        _ => MicProblem::Fatal,
    }
}

/// Lets a log line through at most once per `every`.
#[derive(Debug, Clone)]
pub struct LogLimit {
    every: Duration,
    last: Option<Instant>,
}

impl LogLimit {
    pub fn new(every: Duration) -> Self {
        Self { every, last: None }
    }

    pub fn allow(&mut self, now: Instant) -> bool {
        match self.last {
            Some(last) if now.saturating_duration_since(last) < self.every => false,
            _ => {
                self.last = Some(now);
                true
            }
        }
    }
}

/// Bounds the frames handed from the audio callback to the voice thread:
/// the callback never blocks; when the voice thread falls behind, frames
/// are dropped instead.
#[derive(Debug, Clone)]
pub struct FrameGate {
    in_flight: Arc<AtomicUsize>,
    cap: usize,
}

impl FrameGate {
    pub fn new(cap: usize) -> Self {
        Self { in_flight: Arc::new(AtomicUsize::new(0)), cap }
    }

    /// The callback may hand over one more frame (counted until [`Self::done`]).
    pub fn try_enter(&self) -> bool {
        let mut n = self.in_flight.load(Ordering::Acquire);
        while n < self.cap {
            match self.in_flight.compare_exchange_weak(
                n,
                n + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(now) => n = now,
            }
        }
        false
    }

    /// The voice thread took a frame.
    pub fn done(&self) {
        let mut n = self.in_flight.load(Ordering::Acquire);
        while n > 0 {
            match self.in_flight.compare_exchange_weak(
                n,
                n - 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return,
                Err(now) => n = now,
            }
        }
    }
}

/// While the mic follows the Windows default, whether the default moved
/// to another device (so the mic reopens on it).
pub fn default_moved(open_id: Option<&str>, default_id: Option<&str>) -> bool {
    matches!((open_id, default_id), (Some(open), Some(now)) if open != now)
}

/// The microphone to use when none is chosen: the Windows default, or when
/// Windows names no default (only a "communications" default is set, as with
/// some headsets, or the answer is briefly empty while devices change) the
/// first input device there is. Asked twice, a moment apart, before giving up:
/// "no microphone was found" used to show on PCs whose microphone worked.
fn usable_input(host: &cpal::Host) -> Option<cpal::Device> {
    let find = || {
        host.default_input_device().or_else(|| host.input_devices().ok().and_then(|mut d| d.next()))
    };
    find().or_else(|| {
        std::thread::sleep(Duration::from_millis(200));
        find()
    })
}

/// The Windows default input device's id, without opening it.
pub fn default_input_id() -> Option<String> {
    let device = cpal::default_host().default_input_device()?;
    device.id().ok().map(|id| id.to_string())
}

/// An open microphone. Dropping it closes the device.
pub struct Mic {
    _stream: cpal::Stream,
    name: String,
    id: Option<String>,
    /// Opened on the Windows default (nothing chosen, or the chosen one is gone).
    on_default: bool,
}

impl Mic {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn on_default(&self) -> bool {
        self.on_default
    }

    /// Opens the input device called `device` (the default when `None` or
    /// when no device has that name any more). With `wake`, a Bluetooth
    /// headset whose microphone is asleep is connected first when it is the
    /// chosen one or there is no other microphone. `on_frame` gets each 20 ms
    /// frame of 16 kHz mono audio (on the audio thread: it must not block);
    /// `on_error` hears about problems that are not glitches.
    pub fn open(
        device: Option<&str>,
        wake: bool,
        on_frame: impl FnMut(Vec<f32>) + Send + 'static,
        on_error: impl FnMut(MicProblem, String) + Send + 'static,
    ) -> Result<Self, VoiceError> {
        let host = cpal::default_host();
        let find = || {
            device.and_then(|wanted| {
                let devices: Vec<cpal::Device> = host.input_devices().ok()?.collect();
                let names: Vec<String> = devices.iter().map(device_name).collect();
                pick_device(&names, Some(wanted)).map(|ix| devices[ix].clone())
            })
        };
        let mut chosen = find();
        if chosen.is_none() && wake {
            let none_active = host.default_input_device().is_none();
            if (device.is_some() || none_active) && crate::headset::wake(device, none_active) {
                chosen = find();
            }
        }
        let on_default = chosen.is_none();
        let device = match chosen {
            Some(device) => device,
            None => usable_input(&host).ok_or(VoiceError::NoMicrophone)?,
        };
        let id = device.id().ok().map(|id| id.to_string());
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "Microphone".into());
        let config = device
            .default_input_config()
            .map_err(|e| VoiceError::Microphone(explain(&e.to_string())))?;
        let on_error = errors(on_error);
        let format = config.sample_format();
        let stream_config: cpal::StreamConfig = config.into();
        let resampler = Resampler::new(stream_config.sample_rate, stream_config.channels);
        let stream = match format {
            SampleFormat::F32 => {
                build::<f32>(&device, stream_config, resampler, on_frame, on_error)
            }
            SampleFormat::I16 => {
                build::<i16>(&device, stream_config, resampler, on_frame, on_error)
            }
            SampleFormat::I32 => {
                build::<i32>(&device, stream_config, resampler, on_frame, on_error)
            }
            SampleFormat::U16 => {
                build::<u16>(&device, stream_config, resampler, on_frame, on_error)
            }
            other => {
                return Err(VoiceError::Microphone(format!("unsupported sample format {other}")));
            }
        }?;
        stream.play().map_err(|e| VoiceError::Microphone(explain(&e.to_string())))?;
        Ok(Self { _stream: stream, name, id, on_default })
    }
}

/// A Windows audio error in words, for the ones a Bluetooth headset gives
/// when its voice link does not come up or drops; others stay as they are.
pub fn explain(error: &str) -> String {
    // ERROR_SEM_TIMEOUT and ERROR_NOT_FOUND as HRESULTs.
    if error.contains("-2147024775") {
        "Windows timed out connecting to it. If it is a Bluetooth headset, disconnect it from \
         your phone, reconnect it, or update the PC's Bluetooth driver"
            .into()
    } else if error.contains("-2147023728") {
        "the connection to it dropped. If it is a Bluetooth headset, reconnect it and try again"
            .into()
    } else {
        error.to_string()
    }
}

/// cpal's error callback: glitches are logged at most once a minute and
/// otherwise ignored; the rest go to `on_error`.
fn errors(
    mut on_error: impl FnMut(MicProblem, String) + Send + 'static,
) -> impl FnMut(cpal::Error) + Send + 'static {
    let mut limit = LogLimit::new(Duration::from_secs(60));
    move |err: cpal::Error| match classify(err.kind()) {
        MicProblem::Glitch => {
            if limit.allow(Instant::now()) {
                eprintln!("microphone glitch (kept running): {err}");
            }
        }
        problem => on_error(problem, explain(&err.to_string())),
    }
}

/// The default input device's name, without opening it.
pub fn default_device_name() -> Option<String> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .or_else(|| host.input_devices().ok().and_then(|mut d| d.next()))?;
    device.description().ok().map(|d| d.name().to_string())
}

/// The names of the input devices (microphones), without opening any.
/// Bluetooth headsets whose microphone is asleep are listed too: they are
/// connected when used ([`crate::headset`]).
pub fn input_devices() -> Vec<String> {
    let mut names: Vec<String> = cpal::default_host()
        .input_devices()
        .map(|devices| devices.map(|d| device_name(&d)).collect())
        .unwrap_or_default();
    names.extend(crate::headset::asleep());
    unique(names)
}

/// The names of the output devices (speakers, headphones), without opening any.
pub fn output_devices() -> Vec<String> {
    let Ok(devices) = cpal::default_host().output_devices() else { return Vec::new() };
    unique(devices.map(|d| device_name(&d)).collect())
}

pub(crate) fn device_name(device: &cpal::Device) -> String {
    device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Audio device".into())
}

/// Names in order, each once.
fn unique(names: Vec<String>) -> Vec<String> {
    let mut seen = Vec::new();
    for name in names {
        if !seen.contains(&name) {
            seen.push(name);
        }
    }
    seen
}

/// Which of `names` is the saved device `wanted`: the exact name, else the
/// same name in another case (Windows sometimes changes it). `None` when
/// nothing was chosen or the device is gone (the default is used then).
pub fn pick_device(names: &[String], wanted: Option<&str>) -> Option<usize> {
    let wanted = wanted?.trim();
    if wanted.is_empty() {
        return None;
    }
    names
        .iter()
        .position(|n| n == wanted)
        .or_else(|| names.iter().position(|n| n.eq_ignore_ascii_case(wanted)))
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut resampler: Resampler,
    mut on_frame: impl FnMut(Vec<f32>) + Send + 'static,
    on_error: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, VoiceError>
where
    T: SizedSample,
    f32: cpal::FromSample<T>,
{
    let mut converted: Vec<f32> = Vec::new();
    let mut pending: Vec<f32> = Vec::with_capacity(FRAME * 4);
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                converted.clear();
                converted
                    .extend(data.iter().map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s)));
                resampler.push(&converted, &mut pending);
                while pending.len() >= FRAME {
                    let rest = pending.split_off(FRAME);
                    on_frame(std::mem::replace(&mut pending, rest));
                }
            },
            on_error,
            None,
        )
        .map_err(|e| VoiceError::Microphone(explain(&e.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_device_is_found_by_name() {
        let names: Vec<String> =
            ["Microphone (Realtek)", "Headset (USB)"].map(String::from).to_vec();
        assert_eq!(pick_device(&names, Some("Headset (USB)")), Some(1));
        assert_eq!(pick_device(&names, Some("headset (usb)")), Some(1));
        assert_eq!(pick_device(&names, Some("Gone")), None);
        assert_eq!(pick_device(&names, Some("  ")), None);
        assert_eq!(pick_device(&names, None), None);
        assert_eq!(unique(vec!["a".into(), "b".into(), "a".into()]), ["a", "b"]);
    }

    #[test]
    fn buffer_glitches_never_stop_the_mic() {
        assert_eq!(classify(ErrorKind::Xrun), MicProblem::Glitch);
        assert_eq!(classify(ErrorKind::DeviceChanged), MicProblem::Glitch);
        assert_eq!(classify(ErrorKind::RealtimeDenied), MicProblem::Glitch);
        // Earphones unplugged, the default moved: reopen.
        assert_eq!(classify(ErrorKind::DeviceNotAvailable), MicProblem::Reopen);
        assert_eq!(classify(ErrorKind::StreamInvalidated), MicProblem::Reopen);
        assert_eq!(classify(ErrorKind::PermissionDenied), MicProblem::Fatal);
        assert_eq!(classify(ErrorKind::BackendError), MicProblem::Fatal);
    }

    #[test]
    fn bluetooth_failures_are_said_in_words() {
        let timeout = "Failed to initialize audio client: The semaphore timeout period has \
                       expired. (os error -2147024775)";
        assert!(explain(timeout).contains("timed out"));
        assert!(explain("Element not found. (os error -2147023728)").contains("dropped"));
        assert_eq!(explain("access denied"), "access denied");
    }

    #[test]
    fn glitches_are_logged_once_a_minute() {
        let mut limit = LogLimit::new(Duration::from_secs(60));
        let t = Instant::now();
        assert!(limit.allow(t));
        assert!(!limit.allow(t + Duration::from_secs(1)));
        assert!(!limit.allow(t + Duration::from_secs(59)));
        assert!(limit.allow(t + Duration::from_secs(61)));
        assert!(!limit.allow(t + Duration::from_secs(62)));
    }

    #[test]
    fn the_frame_gate_drops_instead_of_blocking() {
        let gate = FrameGate::new(2);
        assert!(gate.try_enter());
        assert!(gate.try_enter());
        assert!(!gate.try_enter(), "full: the frame is dropped");
        gate.done();
        assert!(gate.try_enter());
        gate.done();
        gate.done();
        gate.done();
        gate.done();
        assert!(gate.try_enter(), "never below zero");
    }

    #[test]
    fn a_new_default_device_reopens_the_mic() {
        assert!(default_moved(Some("{mic-1}"), Some("{headset}")));
        assert!(!default_moved(Some("{mic-1}"), Some("{mic-1}")));
        // No default right now (unplugged, nothing else): cpal reports it.
        assert!(!default_moved(Some("{mic-1}"), None));
        assert!(!default_moved(None, Some("{mic-1}")));
    }

    /// Lists the devices (nothing is opened). Run by hand only.
    #[test]
    #[ignore = "reads this PC's audio devices"]
    fn devices_are_listed() {
        eprintln!("inputs: {:?}", input_devices());
        eprintln!("outputs: {:?}", output_devices());
        assert!(!output_devices().is_empty());
    }

    /// Opens the real default mic for one second (nothing is kept) and checks
    /// that 16 kHz frames arrive. Run by hand only.
    #[test]
    #[ignore = "opens the real microphone"]
    fn the_default_mic_delivers_frames() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mic = Mic::open(
            None,
            false,
            move |frame| {
                let _ = tx.send(frame);
            },
            |_, e| eprintln!("mic error: {e}"),
        )
        .expect("a microphone");
        eprintln!("mic: {}", mic.name());
        std::thread::sleep(std::time::Duration::from_millis(1000));
        drop(mic);
        let frames: Vec<Vec<f32>> = rx.try_iter().collect();
        let peak = frames.iter().flatten().fold(0f32, |m, s| m.max(s.abs()));
        let level = frames
            .iter()
            .map(|f| crate::vad::level_from_rms(crate::vad::rms(f)))
            .fold(0f32, f32::max);
        eprintln!("frames: {}, peak {peak:.4}, max level {level:.2}", frames.len());
        assert!((40..=60).contains(&frames.len()), "{}", frames.len());
        assert!(frames.iter().all(|f| f.len() == FRAME));
    }
}
