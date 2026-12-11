//! Pictures are decoded in a worker process (UI fixes U14.2), like 3D files
//! (`import_worker`): the app starts itself with `--picture-worker <file>`,
//! the worker reads the file and answers requests on its standard input
//! with `bhippi_formats::picture::wire` messages on its standard output. On
//! Windows it runs in a job object held to the load limit, so a 16k texture
//! that needs more memory stops with a clear message and the app keeps
//! running; a decoder crash takes only the worker down.
//!
//! One worker serves one open picture for as long as it is shown: it keeps
//! the full-size image it last decoded, so the viewer's close-up detail
//! (a crop at full resolution) needs no second decode.
//!
//! Requests, one per line:
//! - `decode <part> <layer> <face> <mip> <max_side>`: the image, shrunk to fit;
//! - `region <part> <layer> <face> <mip> <x> <y> <w> <h> <max_side>`: a crop
//!   of the full-size image, shrunk to fit;
//! - `frames <max_side>`: every animation frame, shrunk to fit.

use std::io::{BufRead as _, Read as _, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use bhippi_formats::picture::wire::{self, Message};
use bhippi_formats::picture::{Picture, PictureError, Selection, Surface};

const FLAG: &str = "--picture-worker";

fn write_frame(out: &mut impl std::io::Write, bytes: &[u8]) -> std::io::Result<()> {
    out.write_all(&(bytes.len() as u64).to_le_bytes())?;
    out.write_all(bytes)?;
    out.flush()
}

fn send(out: &mut impl std::io::Write, m: &Message) -> bool {
    write_frame(out, &wire::encode(m)).is_ok()
}

/// In the worker: serves the file named after the flag until stdin closes.
/// Returns the exit code; `None` when this is not a worker.
pub fn run_if_asked() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(FLAG) {
        return None;
    }
    let Some(path) = args.next() else {
        eprintln!("no file given");
        return Some(2);
    };
    let mut out = std::io::stdout().lock();
    let picture = match Picture::open(Path::new(&path)) {
        Ok(p) => p,
        Err(e) => {
            send(&mut out, &Message::Error(e));
            return Some(0);
        }
    };
    if !send(&mut out, &Message::Info(picture.info().clone())) {
        return Some(3);
    }
    // The last full-size image: (selection, vector render size) → pixels.
    let mut kept: Option<((Selection, u32), Surface)> = None;
    let vector = picture.info().format == "SVG";
    let mut full = |sel: Selection, side: u32| -> Result<Surface, PictureError> {
        let key = (sel, if vector { side } else { 0 });
        if let Some((k, s)) = &kept
            && *k == key
        {
            return Ok(s.clone());
        }
        let s = picture.decode(sel, side)?;
        kept = Some((key, s.clone()));
        Ok(s)
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let words: Vec<&str> = line.split_whitespace().collect();
        let n = |i: usize| words.get(i).and_then(|w| w.parse::<u32>().ok()).unwrap_or(0);
        let sel = || Selection { part: n(1), layer: n(2), face: n(3), mip: n(4) };
        let reply = match words.first().copied() {
            Some("decode") => match full(sel(), n(5)) {
                Ok(s) => {
                    Message::Decoded { full: (s.width, s.height), surface: s.fit_within(n(5)) }
                }
                Err(e) => Message::Error(e),
            },
            Some("region") => match full(sel(), n(9)) {
                Ok(s) => Message::Surface(s.crop(n(5), n(6), n(7), n(8)).fit_within(n(9))),
                Err(e) => Message::Error(e),
            },
            Some("frames") => match picture.frames(n(1)) {
                Ok(f) => Message::Frames(f),
                Err(e) => Message::Error(e),
            },
            _ => Message::Error(PictureError::Unsupported("unknown request".into())),
        };
        if !send(&mut out, &reply) {
            return Some(3);
        }
    }
    Some(0)
}

/// The app's side of one worker.
pub struct PictureWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    job: Option<bhippi_governor::Job>,
    budget: Option<u64>,
    errors: Option<std::thread::JoinHandle<String>>,
}

impl PictureWorker {
    /// Starts a worker for `path` held to the load limit; its first answer
    /// (the picture's info, or why it cannot be shown) comes with it.
    pub fn start(path: &Path) -> Result<(Self, Message), String> {
        let exe =
            std::env::current_exe().map_err(|e| format!("Could not start the reader: {e}"))?;
        let mut command = Command::new(exe);
        command
            .arg(FLAG)
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|e| format!("Could not start the reader: {e}"))?;
        let limit = crate::prefs::engine_load_limit();
        let budget = crate::import_worker::budget_for(limit);
        let job = bhippi_governor::Job::hold(
            child.id(),
            budget,
            Some(bhippi_governor::Limits::new(limit).cpu_rate()),
        );
        let mut stderr = child.stderr.take();
        let errors = std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(e) = stderr.as_mut() {
                let _ = e.read_to_string(&mut s);
            }
            s
        });
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("Could not start the reader.".into());
        };
        let mut worker = Self { child, stdin, stdout, job, budget, errors: Some(errors) };
        let first = worker.read()?;
        Ok((worker, first))
    }

    /// Sends one request and waits for its answer.
    pub fn ask(&mut self, request: &str) -> Result<Message, String> {
        if writeln!(self.stdin, "{request}").and_then(|()| self.stdin.flush()).is_err() {
            return Err(self.why_stopped());
        }
        self.read()
    }

    fn read(&mut self) -> Result<Message, String> {
        let mut len = [0u8; 8];
        if self.stdout.read_exact(&mut len).is_err() {
            return Err(self.why_stopped());
        }
        let n = u64::from_le_bytes(len);
        let mut bytes = Vec::new();
        if (&mut self.stdout).take(n).read_to_end(&mut bytes).is_err() || bytes.len() as u64 != n {
            return Err(self.why_stopped());
        }
        wire::decode(&bytes)
    }

    /// The worker went away: out of memory (the load limit), or why.
    fn why_stopped(&mut self) -> String {
        let status = self.child.wait().ok();
        let errors = self.errors.take().and_then(|h| h.join().ok()).unwrap_or_default();
        let near_limit = match (&self.job, self.budget) {
            (Some(job), Some(b)) => job.peak_memory().is_some_and(|p| p >= b / 10 * 9),
            _ => false,
        };
        let out_of_memory = near_limit
            || errors.contains("memory allocation")
            || errors.contains("capacity overflow")
            || status
                .and_then(|s| s.code())
                .is_some_and(|c| c as u32 == 0xC000_0409 || c as u32 == 0xC000_0017);
        if out_of_memory {
            return match self.budget {
                Some(b) => format!(
                    "This picture needs more memory than the load limit allows ({} MB). Raise \
                     the limit in Settings \u{203a} 3D & engine.",
                    b >> 20
                ),
                None => "This picture needs more memory than this PC can give it.".into(),
            };
        }
        let message =
            errors.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
        if message.is_empty() {
            "The picture reader stopped unexpectedly.".into()
        } else {
            format!("The picture reader stopped: {message}")
        }
    }
}

impl Drop for PictureWorker {
    fn drop(&mut self) {
        // Closing stdin ends the worker; the job ends it in any case.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A decode request line.
pub fn decode_request(sel: Selection, max_side: u32) -> String {
    format!("decode {} {} {} {} {max_side}", sel.part, sel.layer, sel.face, sel.mip)
}

/// A close-up request line: the rectangle `(x, y, w, h)` of the full image.
pub fn region_request(sel: Selection, rect: (u32, u32, u32, u32), max_side: u32) -> String {
    let (x, y, w, h) = rect;
    format!("region {} {} {} {} {x} {y} {w} {h} {max_side}", sel.part, sel.layer, sel.face, sel.mip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_read_back() {
        let sel = Selection { part: 2, layer: 1, face: 5, mip: 3 };
        assert_eq!(decode_request(sel, 4096), "decode 2 1 5 3 4096");
        assert_eq!(region_request(sel, (1, 2, 3, 4), 512), "region 2 1 5 3 1 2 3 4 512");
    }
}
