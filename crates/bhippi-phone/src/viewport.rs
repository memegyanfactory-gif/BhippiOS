//! The Game pane's 3D viewport on the phone. The app puts each picture the
//! player makes into a [`FrameTap`]; every watching phone has a thread that
//! takes the newest one, makes it as small as the phone's screen and the
//! connection ask for, and sends it as a JPEG. A picture is sent only after
//! the phone has drawn the ones before, so none ever queue up; with nobody
//! watching the app puts nothing in and nothing runs.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::session::{Link, Out};
use crate::wire::PICTURE;

/// Pictures a second at most.
const MAX_FPS: f32 = 30.;
/// Pictures on their way to the phone at once: one drawn while one travels.
const IN_FLIGHT: usize = 2;
/// A phone that does not say it drew one (the page froze) is tried again.
const LOST_AFTER: Duration = Duration::from_secs(3);
/// When nothing moved for this long a blurry picture is sent again sharp.
const SETTLED: Duration = Duration::from_millis(220);
/// The longest side ever sent.
const MAX_SIDE: u32 = 1920;

/// A picture's bytes, four per pixel: blue, green, red, alpha.
pub type Pixels = Arc<dyn AsRef<[u8]> + Send + Sync>;

#[derive(Clone)]
struct Frame {
    width: u32,
    height: u32,
    bgra: Pixels,
}

/// What the Game pane is doing.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GameState {
    /// `none` (no game), `starting`, `stopped`, `playing`, `paused` or `failed`.
    pub run: &'static str,
    pub name: String,
    /// Why it failed, or what to do.
    pub message: Option<String>,
    /// The selected object's name.
    pub selected: Option<String>,
}

/// What a finger does to the viewport. Places are parts of the picture, 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewInput {
    /// Show the Game pane on the PC, so there is something to watch.
    Open,
    Play,
    Pause,
    Stop,
    /// Turn round what is in front of the camera, in points of the phone.
    Orbit {
        dx: f32,
        dy: f32,
    },
    /// Slide the camera, in points of the phone.
    Pan {
        dx: f32,
        dy: f32,
    },
    /// Nearer (over 1) or farther (under 1).
    Zoom {
        by: f32,
    },
    /// Select what is there.
    Tap {
        x: f32,
        y: f32,
    },
    /// Bring the selection into view.
    Focus,
    /// A finger on the game while it plays.
    Touch {
        id: u64,
        phase: Phase,
        x: f32,
        y: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
}

impl ViewInput {
    /// Reads a phone's `view` message; nothing when it makes no sense.
    pub fn parse(msg: &Value) -> Option<Self> {
        let num = |key: &str| {
            let n = msg.get(key)?.as_f64()? as f32;
            n.is_finite().then_some(n)
        };
        let part = |key: &str| num(key).map(|n| n.clamp(0., 1.));
        let drag = |key: &str| num(key).map(|n| n.clamp(-2000., 2000.));
        Some(match msg.get("a")?.as_str()? {
            "open" => Self::Open,
            "play" => Self::Play,
            "pause" => Self::Pause,
            "stop" => Self::Stop,
            "focus" => Self::Focus,
            "orbit" => Self::Orbit { dx: drag("dx")?, dy: drag("dy")? },
            "pan" => Self::Pan { dx: drag("dx")?, dy: drag("dy")? },
            "zoom" => Self::Zoom { by: num("by")?.clamp(0.1, 10.) },
            "tap" => Self::Tap { x: part("x")?, y: part("y")? },
            "touch" => Self::Touch {
                id: msg.get("id")?.as_u64()?,
                phase: match msg.get("p")?.as_str()? {
                    "down" => Phase::Down,
                    "move" => Phase::Move,
                    "up" => Phase::Up,
                    _ => return None,
                },
                x: part("x")?,
                y: part("y")?,
            },
            _ => return None,
        })
    }

    /// Whether this plays the game rather than looks at it. It then needs
    /// what the trackpad needs: phones allowed to control, and not paused.
    pub fn is_control(&self) -> bool {
        matches!(self, Self::Touch { .. })
    }
}

#[derive(Default)]
struct Shown {
    frame: Option<Frame>,
    frames: u64,
    state: GameState,
    states: u64,
}

/// Where the app leaves the newest picture and the pane's state.
#[derive(Default)]
pub struct FrameTap {
    shown: Mutex<Shown>,
    changed: Condvar,
}

impl FrameTap {
    fn shown(&self) -> MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new picture; the one before is forgotten.
    pub fn put(&self, width: u32, height: u32, bgra: Pixels) {
        if width == 0 || height == 0 || (*bgra).as_ref().len() < (width * height * 4) as usize {
            return;
        }
        let mut shown = self.shown();
        shown.frame = Some(Frame { width, height, bgra });
        shown.frames += 1;
        self.changed.notify_all();
    }

    pub fn set_state(&self, state: GameState) {
        let mut shown = self.shown();
        if shown.state != state {
            shown.state = state;
            shown.states += 1;
            self.changed.notify_all();
        }
    }

    /// Nobody watches: the picture's memory goes.
    pub fn clear(&self) {
        self.shown().frame = None;
    }

    fn wake(&self) {
        self.changed.notify_all();
    }
}

/// `frame` made `to` wide and high, as RGB: each pixel the mean of those it
/// covers.
fn shrink(bgra: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let (fw, fh) = (from.0 as usize, from.1 as usize);
    let (tw, th) = (to.0 as usize, to.1 as usize);
    let mut out = Vec::with_capacity(tw * th * 3);
    if from == to {
        for p in bgra[..fw * fh * 4].as_chunks::<4>().0 {
            out.extend_from_slice(&[p[2], p[1], p[0]]);
        }
        return out;
    }
    let columns: Vec<(usize, usize)> =
        (0..tw).map(|x| (x * fw / tw, ((x + 1) * fw / tw).max(x * fw / tw + 1))).collect();
    let mut sums = vec![[0u32; 3]; tw];
    for y in 0..th {
        let (top, bottom) = (y * fh / th, ((y + 1) * fh / th).max(y * fh / th + 1));
        sums.fill([0; 3]);
        for line in bgra[top * fw * 4..bottom * fw * 4].chunks_exact(fw * 4) {
            for (sum, (a, b)) in sums.iter_mut().zip(&columns) {
                for p in line[a * 4..b * 4].as_chunks::<4>().0 {
                    sum[0] += u32::from(p[2]);
                    sum[1] += u32::from(p[1]);
                    sum[2] += u32::from(p[0]);
                }
            }
        }
        for (sum, (a, b)) in sums.iter().zip(&columns) {
            let n = ((b - a) * (bottom - top)) as u32;
            out.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    out
}

/// The size sent for a picture on a screen of `screen` pixels (fitted
/// inside it, never enlarged), at `scale` of that.
fn fitted(frame: (u32, u32), screen: (u32, u32), scale: f32) -> (u32, u32) {
    let (fw, fh) = (frame.0 as f32, frame.1 as f32);
    let fit = (screen.0 as f32 / fw).min(screen.1 as f32 / fh).min(1.);
    let fit = fit.min(MAX_SIDE as f32 / fw.max(fh)) * scale;
    (((fw * fit).round() as u32).max(2), ((fh * fit).round() as u32).max(2))
}

/// How sharp and how often, following how long pictures take to arrive.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pace {
    quality: u8,
    scale: f32,
    /// Milliseconds from sent to drawn, smoothed.
    trip: f32,
}

impl Default for Pace {
    fn default() -> Self {
        Self { quality: 70, scale: 1., trip: 40. }
    }
}

impl Pace {
    fn drawn(&mut self, took: Duration) {
        let ms = took.as_secs_f32() * 1000.;
        self.trip += (ms - self.trip) * 0.3;
        if self.trip > 110. {
            // Softer first, then smaller.
            if self.quality > 45 {
                self.quality -= 5;
            } else {
                self.scale = (self.scale * 0.85).max(0.4);
            }
            // Judged again on the new size, not on the old trips.
            self.trip = 80.;
        } else if self.trip < 55. {
            if self.scale < 1. {
                self.scale = (self.scale * 1.05).min(1.);
            } else if self.quality < 78 {
                self.quality += 1;
            }
        }
    }
}

/// `[PICTURE, number (4 bytes, little end first), JPEG…]`.
fn picture(number: u32, rgb: &[u8], size: (u32, u32), quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(64 * 1024);
    out.push(PICTURE);
    out.extend_from_slice(&number.to_le_bytes());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode(rgb, size.0, size.1, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// One phone looking at the viewport. Ends when dropped.
pub struct Watch {
    tap: Arc<FrameTap>,
    over: Arc<AtomicBool>,
    drawn: Arc<AtomicU32>,
    screen: Arc<Mutex<(u32, u32)>>,
}

impl Watch {
    /// `gone` runs when the watching ends.
    pub fn start(
        tap: Arc<FrameTap>,
        link: Arc<Link>,
        screen: (u32, u32),
        gone: impl FnOnce() + Send + 'static,
    ) -> Self {
        let watch = Self {
            tap: tap.clone(),
            over: Arc::default(),
            drawn: Arc::default(),
            screen: Arc::new(Mutex::new((1, 1))),
        };
        watch.resize(screen);
        let (over, drawn, size) = (watch.over.clone(), watch.drawn.clone(), watch.screen.clone());
        let _ = std::thread::Builder::new().name("bhippi-phone-view".into()).spawn(move || {
            stream(&tap, &link.out, &over, &link.closed, &drawn, &size);
            gone();
        });
        watch
    }

    /// The phone was turned: pixels of the space the picture has there.
    pub fn resize(&self, screen: (u32, u32)) {
        let size = (screen.0.clamp(64, 4096), screen.1.clamp(64, 4096));
        *self.screen.lock().unwrap_or_else(PoisonError::into_inner) = size;
        self.tap.wake();
    }

    /// The phone drew picture `number`.
    pub fn ack(&self, number: u32) {
        self.drawn.fetch_max(number, Ordering::SeqCst);
        // Under the lock, so the thread cannot miss it between look and wait.
        drop(self.tap.shown());
        self.tap.wake();
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        drop(self.tap.shown());
        self.tap.wake();
    }
}

fn stream(
    tap: &FrameTap,
    out: &Sender<Out>,
    over: &AtomicBool,
    closed: &AtomicBool,
    drawn: &AtomicU32,
    screen: &Mutex<(u32, u32)>,
) {
    let mut pace = Pace::default();
    let (mut frames, mut states) = (0, None);
    let mut number = 0u32;
    let mut flying: VecDeque<(u32, Instant)> = VecDeque::new();
    // What the phone shows: its pixels, size and quality.
    let mut last: Option<(Vec<u8>, (u32, u32), u8)> = None;
    let mut last_sent = Instant::now();
    let mut shown_on = (0, 0);
    loop {
        // Wait for a picture to send and room for it, or a new state.
        let (frame, sharp, space) = {
            let mut shown = tap.shown();
            loop {
                if over.load(Ordering::SeqCst) || closed.load(Ordering::SeqCst) {
                    return;
                }
                if states != Some(shown.states) {
                    states = Some(shown.states);
                    let msg = json!({"t":"view_state","state":shown.state});
                    if out.send(Out::Json(msg)).is_err() {
                        return;
                    }
                }
                let seen = drawn.load(Ordering::SeqCst);
                while flying.front().is_some_and(|(n, _)| *n <= seen) {
                    let (n, at) = flying.pop_front().expect("just seen");
                    if n == seen {
                        pace.drawn(at.elapsed());
                    }
                }
                if flying.front().is_some_and(|(_, at)| at.elapsed() > LOST_AFTER) {
                    flying.clear();
                }
                let space = *screen.lock().unwrap_or_else(PoisonError::into_inner);
                let now = Instant::now();
                let gap = Duration::from_secs_f32(1. / MAX_FPS).saturating_sub(now - last_sent);
                let fresh = shown.frames != frames || space != shown_on;
                let blurry = last.as_ref().is_some_and(|(_, size, quality)| {
                    shown.frame.as_ref().is_some_and(|f| {
                        *quality < 80 || *size != fitted((f.width, f.height), space, 1.)
                    })
                });
                let sharp = !fresh && blurry && now - last_sent >= SETTLED;
                if flying.len() < IN_FLIGHT
                    && gap.is_zero()
                    && (fresh || sharp)
                    && let Some(frame) = shown.frame.clone()
                {
                    (frames, shown_on) = (shown.frames, space);
                    break (frame, sharp, space);
                }
                let wait = if fresh && flying.len() < IN_FLIGHT && shown.frame.is_some() {
                    gap.max(Duration::from_millis(1))
                } else if blurry && flying.is_empty() {
                    SETTLED.saturating_sub(now - last_sent).max(Duration::from_millis(1))
                } else {
                    Duration::from_secs(1)
                };
                shown =
                    tap.changed.wait_timeout(shown, wait).unwrap_or_else(PoisonError::into_inner).0;
            }
        };
        let (quality, scale) = if sharp { (86, 1.) } else { (pace.quality, pace.scale) };
        let from = (frame.width, frame.height);
        let size = fitted(from, space, scale);
        let rgb = shrink((*frame.bgra).as_ref(), from, size);
        drop(frame);
        // The same picture again (a paused or still game) is not sent.
        if !sharp && last.as_ref().is_some_and(|(p, s, _)| *s == size && *p == rgb) {
            last_sent = Instant::now();
            continue;
        }
        number += 1;
        let Some(bytes) = picture(number, &rgb, size, quality) else { continue };
        last = Some((rgb, size, quality));
        last_sent = Instant::now();
        flying.push_back((number, last_sent));
        if out.send(Out::Picture(bytes)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;
    use std::sync::mpsc::{self, Receiver};

    use super::*;

    fn plain(width: u32, height: u32, grey: u8) -> Pixels {
        Arc::new(vec![grey; (width * height * 4) as usize])
    }

    #[test]
    fn pictures_are_fitted_to_the_phone_and_never_enlarged() {
        assert_eq!(fitted((1600, 900), (800, 800), 1.), (800, 450));
        assert_eq!(fitted((400, 300), (2000, 2000), 1.), (400, 300));
        assert_eq!(fitted((1600, 900), (800, 800), 0.5), (400, 225));
        let bgra: Vec<u8> = [[10, 20, 30, 255], [30, 40, 50, 255]].concat().repeat(2);
        assert_eq!(shrink(&bgra, (2, 2), (1, 1)), [40, 30, 20], "the mean, as RGB");
        assert_eq!(shrink(&bgra, (2, 2), (2, 2))[..6], [30, 20, 10, 50, 40, 30]);
    }

    #[test]
    fn a_slow_connection_gets_softer_then_smaller_pictures() {
        let mut pace = Pace::default();
        for _ in 0..60 {
            pace.drawn(Duration::from_millis(400));
        }
        assert_eq!((pace.quality, pace.scale), (45, 0.4));
        for _ in 0..200 {
            pace.drawn(Duration::from_millis(15));
        }
        assert_eq!((pace.quality, pace.scale), (78, 1.));
    }

    #[test]
    fn messages_become_inputs_within_bounds() {
        let read = |v: Value| ViewInput::parse(&v);
        assert_eq!(read(json!({"a":"tap","x":1.7,"y":-1})), Some(ViewInput::Tap { x: 1., y: 0. }));
        assert_eq!(read(json!({"a":"zoom","by":1000})), Some(ViewInput::Zoom { by: 10. }));
        assert_eq!(read(json!({"a":"orbit","dx":1})), None);
        assert_eq!(read(json!({"a":"format_disk"})), None);
        let touch = read(json!({"a":"touch","id":1,"p":"down","x":0.5,"y":0.5})).unwrap();
        assert!(touch.is_control());
        assert!(!ViewInput::Orbit { dx: 0., dy: 0. }.is_control());
    }

    fn watching() -> (Arc<FrameTap>, Watch, Receiver<Out>, Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        let device = crate::pairing::Device {
            id: "d".into(),
            name: "n".into(),
            token_hash: String::new(),
            paired_at: 0,
            last_seen: 0,
            last_address: String::new(),
        };
        let here: IpAddr = "127.0.0.1".parse().unwrap();
        let link = Arc::new(Link::new(1, &device, here, tx, String::new()));
        let tap = Arc::new(FrameTap::default());
        let (gone_tx, gone) = mpsc::channel();
        let watch = Watch::start(tap.clone(), link, (320, 320), move || {
            let _ = gone_tx.send(());
        });
        (tap, watch, rx, gone)
    }

    fn pictures(rx: &Receiver<Out>, wait: u64) -> Vec<u32> {
        let mut out = Vec::new();
        while let Ok(m) = rx.recv_timeout(Duration::from_millis(wait)) {
            if let Out::Picture(p) = m {
                assert_eq!((p[0], &p[5..7]), (PICTURE, &[0xff, 0xd8][..]), "a JPEG");
                out.push(u32::from_le_bytes(p[1..5].try_into().unwrap()));
            }
        }
        out
    }

    #[test]
    fn pictures_never_queue_and_the_same_one_is_not_sent_twice() {
        let (tap, watch, rx, gone) = watching();
        // Many pictures and a phone that draws none: only two travel.
        for n in 0..40 {
            tap.put(64, 64, plain(64, 64, n * 5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(pictures(&rx, 150), [1, 2]);
        watch.ack(2);
        // The newest is sent; drawn and still, once more sharp; then nothing.
        assert_eq!(pictures(&rx, 150), [3]);
        watch.ack(3);
        assert_eq!(pictures(&rx, 400), [4]);
        watch.ack(4);
        tap.put(64, 64, plain(64, 64, 195));
        assert!(pictures(&rx, 400).is_empty(), "nothing changed");
        tap.set_state(GameState { run: "playing", ..Default::default() });
        let state = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(state, Out::Json(v) if v["state"]["run"] == "playing"));
        drop(watch);
        gone.recv_timeout(Duration::from_secs(1)).expect("the watching ended");
    }
}
