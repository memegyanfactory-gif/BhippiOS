//! The player as a window sees it: a process of its own ([`play`] is what
//! runs in it), what it says, and its newest picture as something that can
//! be painted. Nobody waits for anybody: the player says when there is
//! something new, and whoever shows it takes what is there by then.
//!
//! One player is kept for a while when nobody needs it, so the next video
//! opens at once.

use std::io::{BufReader, stdin, stdout};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use bhippi_film::host::Program;
use bhippi_film::play::{Remote, Screen, serve};
use bhippi_film::talk::{Ask, Said, Say, Shown, Trouble};
use bhippi_frames::{FrameReader, FrameWriter};
use bhippi_video::doc::Video;
use gpui::RenderImage;

/// No picture is larger than this.
pub const MOST: [u32; 2] = [3_840, 2_160];
/// So long a player nobody needs is kept.
const KEPT: Duration = Duration::from_secs(300);
/// How the program is told to be the player.
pub(crate) const PLAY: &str = "--video";

/// Numbers for films: never the same twice, whoever opens them.
static FILMS: AtomicU64 = AtomicU64::new(1);
static PLAYERS: AtomicU32 = AtomicU32::new(0);
/// The part of the computer that players may use, in percent.
static LIMIT: AtomicU32 = AtomicU32::new(75);
/// The one that is kept, and which time it was put there.
static RESTS: Mutex<Option<(Player, u64)>> = Mutex::new(None);

pub fn set_limit(percent: u32) {
    LIMIT.store(percent, Ordering::Relaxed);
}

pub(crate) fn limit() -> u32 {
    LIMIT.load(Ordering::Relaxed)
}

pub(crate) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ------------------------------------------------- in the other process

/// Paints into memory that the window reads.
struct Shared(FrameWriter);

impl Screen for Shared {
    fn show(&mut self, size: [u32; 2], paint: &mut dyn FnMut(&mut [u8])) -> u64 {
        let fill = |out: &mut [u8]| {
            paint(out);
            true
        };
        self.0.write_with(size[0], size[1], fill).unwrap_or(0)
    }
}

/// This process plays, until nobody speaks to it any more. `name` is where
/// its pictures go.
pub(crate) fn play(name: &str) -> Result<(), String> {
    let screen = FrameWriter::create(name, MOST[0], MOST[1]).map_err(|e| e.to_string())?;
    serve(Shared(screen), BufReader::new(stdin()), stdout());
    Ok(())
}

// ----------------------------------------------------------- the window

/// A picture, ready to be painted, and what was said of it.
pub struct Painted {
    pub image: Arc<RenderImage>,
    pub shown: Shown,
}

/// What came since the last time.
#[derive(Default)]
pub struct News {
    pub words: Vec<Say>,
    /// Only the newest.
    pub picture: Option<Painted>,
}

/// Where the player's words arrive.
#[derive(Default)]
struct Ear {
    /// Only this film is listened to. 0: none.
    film: u64,
    news: News,
    bell: Option<Sender<()>>,
    /// The player will never play again.
    lost: bool,
}

struct Player {
    remote: Remote,
    ear: Arc<Mutex<Ear>>,
}

/// A player, for as long as it is needed.
pub struct Stage {
    player: Option<Player>,
}

impl Stage {
    /// The one that rests, or a new one. The bell rings when there are
    /// [`news`](Self::news).
    pub fn take() -> (Self, Receiver<()>) {
        let rests = locked(&RESTS).take().map(|(p, _)| p);
        let player = rests.unwrap_or_else(Player::start);
        let (bell, rings) = async_channel::bounded(1);
        locked(&player.ear).bell = Some(bell);
        (Self { player: Some(player) }, rings)
    }

    /// Opens a film and shows this moment of it.
    pub fn open(&self, path: &Path, copies: Option<PathBuf>, at: i64) {
        if let Some((player, film)) = self.next() {
            player.remote.ask(Ask::Open { film, path: path.into(), copies, at });
        }
    }

    /// Opens a video that is being made and shows this moment of it, or of
    /// the one of its comps. Its files are found from `base` on.
    pub fn video(
        &self,
        video: Arc<Video>,
        (base, copies): (&Path, Option<&Path>),
        comp: Option<&str>,
        at: i64,
    ) {
        if let Some((player, film)) = self.next() {
            player.remote.video(film, video, (base, copies), comp, at);
        }
    }

    /// It looks like this now. Only what is different is told.
    pub fn change(&self, video: Arc<Video>) {
        if let Some(player) = &self.player {
            player.remote.change(video);
        }
    }

    /// Nothing of what was open before is listened to from now on.
    fn next(&self) -> Option<(&Player, u64)> {
        let player = self.player.as_ref()?;
        let film = FILMS.fetch_add(1, Ordering::Relaxed);
        let mut ear = locked(&player.ear);
        (ear.film, ear.news) = (film, News::default());
        if ear.lost {
            // It said so once and says nothing more.
            let error = Trouble {
                code: "player_lost".into(),
                message: "The video player does not run.".into(),
                fix: "Open the video once more.".into(),
            };
            ear.hear(Say::Failed { error });
        }
        drop(ear);
        Some((player, film))
    }

    /// Never waits.
    pub fn ask(&self, ask: Ask) {
        if let Some(player) = &self.player {
            player.remote.ask(ask);
        }
    }

    /// Everything new, once.
    pub fn news(&self) -> News {
        let Some(player) = &self.player else { return News::default() };
        std::mem::take(&mut locked(&player.ear).news)
    }
}

/// Puts the player back, and lets it go when nobody comes for it.
impl Drop for Stage {
    fn drop(&mut self) {
        static TIMES: AtomicU64 = AtomicU64::new(0);
        let Some(player) = self.player.take() else { return };
        player.remote.ask(Ask::Close);
        let mut ear = locked(&player.ear);
        let lost = ear.lost;
        *ear = Ear { lost, ..Ear::default() };
        drop(ear);
        let mut rests = locked(&RESTS);
        if lost || rests.is_some() {
            return;
        }
        let time = TIMES.fetch_add(1, Ordering::Relaxed);
        *rests = Some((player, time));
        drop(rests);
        let _ = std::thread::Builder::new().name("video rests".into()).spawn(move || {
            std::thread::sleep(KEPT);
            // Not one that was taken and put back meanwhile.
            let gone = locked(&RESTS).take_if(|(_, t)| *t == time);
            drop(gone);
        });
    }
}

impl Ear {
    fn hear(&mut self, say: Say) {
        self.news.words.push(say);
        self.ring();
    }

    fn ring(&self) {
        if let Some(bell) = &self.bell {
            // Full: it rings already.
            let _ = bell.try_send(());
        }
    }
}

impl Player {
    fn start() -> Self {
        let n = PLAYERS.fetch_add(1, Ordering::Relaxed);
        let name = format!("Local\\bhippi-video-{}-{n}", std::process::id());
        let program = Program {
            exe: std::env::current_exe().unwrap_or_default(),
            args: vec![PLAY.into(), name.clone()],
            env: Vec::new(),
            limit: Some(limit()),
            quiet: false,
        };
        let ear = Arc::new(Mutex::new(Ear::default()));
        let to = ear.clone();
        let mut eye = Eye { name, reader: None, held: None };
        let remote = Remote::start(program, move |Said { film, say }| {
            let shown = match say {
                Say::Shown(shown) => shown,
                Say::Ready => return eye.blink(),
                say => {
                    let mut ear = locked(&to);
                    ear.lost |=
                        matches!(&say, Say::Failed { error } if error.code == "player_lost");
                    if film == ear.film {
                        ear.hear(say);
                    }
                    return;
                }
            };
            let Some(image) = eye.see(&shown) else { return };
            let mut ear = locked(&to);
            // The one before was never painted: it goes just so.
            if film == ear.film {
                ear.news.picture = Some(Painted { image, shown });
                ear.ring();
            }
        });
        Self { remote, ear }
    }
}

/// Reads the pictures the player paints.
struct Eye {
    name: String,
    reader: Option<FrameReader>,
    /// Read before anything was said of it.
    held: Option<(u64, Arc<RenderImage>)>,
}

impl Eye {
    /// The player is a new one: so is its memory.
    fn blink(&mut self) {
        (self.reader, self.held) = (None, None);
    }

    /// The picture that was spoken of. None when a newer one is there: that
    /// one is spoken of next.
    fn see(&mut self, shown: &Shown) -> Option<Arc<RenderImage>> {
        if self.reader.is_none() {
            self.reader = FrameReader::open(&self.name, MOST[0], MOST[1]).ok();
        }
        if let Some(f) = self.reader.as_mut().and_then(FrameReader::read)
            && let Some(image) = drawable([f.width, f.height], f.bgra)
        {
            self.held = Some((f.sequence, image));
        }
        self.held.take_if(|(n, _)| *n == shown.sequence).map(|(_, image)| image)
    }
}

/// Blue, green, red and see-through as something GPUI paints.
pub fn drawable(size: [u32; 2], bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
    let all = image::RgbaImage::from_raw(size[0], size[1], bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(all)])))
}
