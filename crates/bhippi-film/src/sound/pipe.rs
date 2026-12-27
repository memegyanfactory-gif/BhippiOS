//! Sound that nobody else here can read, through FFmpeg.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout};

use bhippi_geom::CommandError;

use super::{About, Packet, Packets, RATE};
use crate::reader::{By, ONLY, SoundFacts, command, input, sound_of, trouble};
use crate::ticks;

pub struct Reader {
    path: PathBuf,
    child: Child,
    pipe: ChildStdout,
    channels: usize,
    /// Where it begins, for its first packet.
    from: Option<i64>,
    /// Bytes of a sample that is not complete yet.
    rest: Vec<u8>,
    said: SoundFacts,
    end: i64,
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn open(path: &Path) -> Result<Reader, CommandError> {
    let Some((said, end)) = sound_of(path)? else {
        return Err(trouble("no_sound", path, "There is no sound in it.", ""));
    };
    let channels = said.channels.clamp(1, 16) as usize;
    let (child, pipe) = start(path, 0)?;
    let path = path.to_path_buf();
    Ok(Reader { path, child, pipe, channels, from: Some(0), rest: Vec::new(), said, end })
}

fn start(path: &Path, from: i64) -> Result<(Child, ChildStdout), CommandError> {
    let mut cmd = command("ffmpeg", path)?;
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "2"]).args(ONLY);
    if from > 0 {
        cmd.args(["-ss", &format!("{:.6}", ticks::seconds(from))]);
    }
    cmd.arg("-i").arg(input(path));
    // Holes become silence, and the first sample is the film's beginning.
    let even = format!("aresample={RATE}:async=1:first_pts=0");
    cmd.args(["-map", "0:a:0", "-vn", "-af", &even, "-f", "f32le", "pipe:1"]);
    let failed = || trouble("cannot_read", path, "FFmpeg cannot read its sound.", "");
    let mut child = cmd.spawn().map_err(|_| failed())?;
    let Some(pipe) = child.stdout.take() else { return Err(failed()) };
    Ok((child, pipe))
}

impl Packets for Reader {
    fn about(&self) -> About {
        About { sound: self.said.clone(), end: Some(self.end), by: By::Ffmpeg }
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Option<Packet> {
        let mut all = vec![0; 1 << 16];
        let whole = self.channels * 4;
        loop {
            let n = self.pipe.read(&mut all).ok().filter(|n| *n > 0)?;
            self.rest.extend_from_slice(&all[..n]);
            let end = self.rest.len() / whole * whole;
            if end == 0 {
                continue;
            }
            out.clear();
            let bytes = self.rest[..end].as_chunks::<4>().0;
            out.extend(bytes.iter().map(|b| f32::from_le_bytes(*b)));
            self.rest.drain(..end);
            return Some(Packet { at: self.from.take(), rate: RATE, channels: self.channels });
        }
    }

    fn go(&mut self, at: i64) -> Option<()> {
        // Thousandths of a second can be written exactly.
        let at = at.max(0) / (ticks::SECOND / 1000) * (ticks::SECOND / 1000);
        let _ = self.child.kill();
        let _ = self.child.wait();
        (self.child, self.pipe) = start(&self.path, at).ok()?;
        self.from = Some(at);
        self.rest.clear();
        Some(())
    }
}
