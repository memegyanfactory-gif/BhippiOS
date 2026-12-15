//! Lists the microphones (sleeping Bluetooth headsets too), opens one the
//! way voice does and says whether sound arrives. Only levels are measured;
//! no audio is kept, saved or sent. WARNING: it connects the headset's
//! microphone link, which can interrupt or drop its music. Ask the person
//! using the PC before running it.
//!
//! ```text
//! cargo run -p bhippi-voice --example headset_mic [-- "Headset (Name)"]
//! ```

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bhippi_voice::{capture, headset};

fn main() {
    let chosen = std::env::args().nth(1);
    println!("asleep: {:?}", headset::asleep());
    println!("listed: {:?}", capture::input_devices());
    println!("default: {:?}", capture::default_device_name());
    let heard = Arc::new(Mutex::new((0usize, 0f32)));
    let sink = heard.clone();
    let started = Instant::now();
    let mic = capture::Mic::open(
        chosen.as_deref(),
        true,
        move |frame| {
            let mut heard = sink.lock().unwrap_or_else(|e| e.into_inner());
            heard.0 += 1;
            heard.1 = frame.iter().fold(heard.1, |peak, s| peak.max(s.abs()));
        },
        |problem, why| println!("{problem:?}: {why}"),
    );
    match mic {
        Ok(mic) => {
            println!("opened {} in {} ms", mic.name(), started.elapsed().as_millis());
            std::thread::sleep(Duration::from_secs(3));
            let (frames, peak) = *heard.lock().unwrap_or_else(|e| e.into_inner());
            println!("{frames} frames of 20 ms in 3 s, peak level {peak:.4}");
        }
        Err(err) => println!("failed: {err}"),
    }
}
