//! The microphone, through `cpal` (WASAPI on Windows, shared mode, so
//! other apps keep using it too). Audio arrives on cpal's thread, is turned
//! into 16 kHz mono and handed over in [`FRAME`]-sized chunks.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};

use crate::resample::Resampler;
use crate::{FRAME, VoiceError};

/// An open microphone. Dropping it closes the device.
pub struct Mic {
    _stream: cpal::Stream,
    name: String,
}

impl Mic {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Opens the input device called `device` (the default when `None` or
    /// when no device has that name any more). `on_frame` gets each 20 ms
    /// frame of 16 kHz mono audio; `on_error` hears about a lost device.
    pub fn open(
        device: Option<&str>,
        on_frame: impl FnMut(Vec<f32>) + Send + 'static,
        on_error: impl FnMut(String) + Send + 'static,
    ) -> Result<Self, VoiceError> {
        let host = cpal::default_host();
        let chosen = device.and_then(|wanted| {
            let devices: Vec<cpal::Device> = host.input_devices().ok()?.collect();
            let names: Vec<String> = devices.iter().map(device_name).collect();
            pick_device(&names, Some(wanted)).map(|ix| devices[ix].clone())
        });
        let device = match chosen {
            Some(device) => device,
            None => host.default_input_device().ok_or(VoiceError::NoMicrophone)?,
        };
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "Microphone".into());
        let config =
            device.default_input_config().map_err(|e| VoiceError::Microphone(e.to_string()))?;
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
        stream.play().map_err(|e| VoiceError::Microphone(e.to_string()))?;
        Ok(Self { _stream: stream, name })
    }
}

/// The default input device's name, without opening it.
pub fn default_device_name() -> Option<String> {
    let device = cpal::default_host().default_input_device()?;
    device.description().ok().map(|d| d.name().to_string())
}

/// The names of the input devices (microphones), without opening any.
pub fn input_devices() -> Vec<String> {
    let Ok(devices) = cpal::default_host().input_devices() else { return Vec::new() };
    unique(devices.map(|d| device_name(&d)).collect())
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
    mut on_error: impl FnMut(String) + Send + 'static,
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
            move |err| on_error(err.to_string()),
            None,
        )
        .map_err(|e| VoiceError::Microphone(e.to_string()))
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
            move |frame| {
                let _ = tx.send(frame);
            },
            |e| eprintln!("mic error: {e}"),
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
