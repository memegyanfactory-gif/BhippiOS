//! Writes the conversation's sound cues as WAV files, to listen to them:
//! `cargo run -p bhippi-voice --example write_cues -- <folder> [volume]`.
//! Nothing is played.

use bhippi_voice::sounds::{Cue, DEFAULT_VOLUME};

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    let volume = args.next().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_VOLUME);
    if let Err(err) = std::fs::create_dir_all(&dir) {
        eprintln!("{}: {err}", dir.display());
        std::process::exit(1);
    }
    for cue in Cue::ALL {
        let path = dir.join(format!("bhippi-{}.wav", cue.id()));
        match std::fs::write(&path, cue.wav(volume)) {
            Ok(()) => println!("{} ({} ms)", path.display(), cue.duration_ms()),
            Err(err) => {
                eprintln!("{}: {err}", path.display());
                std::process::exit(1);
            }
        }
    }
}
