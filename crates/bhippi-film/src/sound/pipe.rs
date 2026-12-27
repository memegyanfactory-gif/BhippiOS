//! Sound that nobody else here can read, through FFmpeg.

use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout};

use bhippi_geom::CommandError;

use super::{Packet, Packets, RATE};
use crate::reader::{ONLY, command, input, sound_of, trouble};

pub struct Reader {
    child: Child,
    pipe: ChildStdout,
    channels: usize,
    first: bool,
    /// Bytes of a sample that is not complete yet.
    rest: Vec<u8>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn open(path: &Path) -> Result<Reader, CommandError> {
    let facts = sound_of(path)?;
    let Some(channels) = facts.map(|f| f.channels.clamp(1, 16) as usize) else {
        return Err(trouble("no_sound", path, "There is no sound in it.", ""));
    };
    let mut cmd = command("ffmpeg", path)?;
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "2"]).args(ONLY);
    cmd.arg("-i").arg(input(path));
    // Holes become silence, and the first sample is the film's beginning.
    let even = format!("aresample={RATE}:async=1:first_pts=0");
    cmd.args(["-map", "0:a:0", "-vn", "-af", &even, "-f", "f32le", "pipe:1"]);
    let failed = || trouble("cannot_read", path, "FFmpeg cannot read its sound.", "");
    let mut child = cmd.spawn().map_err(|_| failed())?;
    let Some(pipe) = child.stdout.take() else { return Err(failed()) };
    Ok(Reader { child, pipe, channels, first: true, rest: Vec::new() })
}

impl Packets for Reader {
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
            let at = std::mem::take(&mut self.first).then_some(0);
            return Some(Packet { at, rate: RATE, channels: self.channels });
        }
    }
}
