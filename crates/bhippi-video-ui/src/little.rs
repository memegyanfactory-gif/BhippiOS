//! Small pictures that are drawn, not read: what a title, an effect or a way
//! from one clip to the next looks like on this video. Each is a little
//! video of its own, made with the same commands and drawn by the same
//! painter as the real one, so a tile never promises anything else than what
//! one gets.
//!
//! One thread draws them, one after the other.

use std::borrow::Cow;
use std::sync::{Arc, LazyLock, mpsc};

use async_channel::Sender;
use bhippi_film::copy::Strip;
use bhippi_film::draw::{Painter, Pictures};
use bhippi_film::picture::{Picture, Pixels, Planes};
use bhippi_film::ticks;
use bhippi_video::doc::Source;
use bhippi_video::seen::{Eye, Files};
use bhippi_video::{Facts, Id, Rate, Video, World, run};
use gpui::RenderImage;

use crate::stage::drawable;

/// How large the video of a tile thinks it is.
const TILE: [u32; 2] = [960, 540];
/// How large the pictures are that are made up.
const MADE: [u32; 2] = [320, 180];
/// Pictures of films that are kept from one tile to the next.
const KEPT: usize = 16;

/// What a source shows in a little picture.
#[derive(Clone)]
pub(crate) enum Show {
    /// The film itself.
    Film(Arc<Strip>),
    /// Always this one of its pictures.
    One(Arc<Strip>, usize),
    /// A lake in the evening or at night, for videos with nothing in them.
    Evening,
    Night,
    /// Somebody in front of a green wall.
    Green,
}

impl Show {
    /// Whether both show the same.
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Film(a), Self::Film(b)) => Arc::ptr_eq(a, b),
            (Self::One(a, i), Self::One(b, k)) => Arc::ptr_eq(a, b) && i == k,
            (Self::Evening, Self::Evening)
            | (Self::Night, Self::Night)
            | (Self::Green, Self::Green) => true,
            _ => false,
        }
    }

    fn size(&self) -> [u32; 2] {
        match self {
            Self::Film(s) | Self::One(s, _) => s.size,
            _ => MADE,
        }
    }
}

/// A video with what its sources show.
pub(crate) struct Little {
    eye: Eye,
    comp: Option<Id>,
    shows: Vec<(Id, Show)>,
    /// Drawn so many times as large; only the part around this point is seen.
    near: Option<(f32, [f32; 2])>,
}

struct Around<'a>(&'a [(Id, Show)]);

impl World for Around<'_> {
    fn file(&self, path: &str) -> Result<(String, Facts), String> {
        let show = self.0.iter().find(|(id, _)| **id == *path).ok_or("There is no such file")?;
        let facts = Facts { seconds: Some(600.0), picture: Some(show.1.size()), sound: false };
        Ok((path.into(), facts))
    }
}

impl Little {
    /// These commands on a new video, with sources called `a`, `b` and so on.
    pub fn tried(text: &str, shows: impl IntoIterator<Item = Show>) -> Option<Arc<Self>> {
        let names = ["a", "b", "c"].map(Id::from);
        let shows: Vec<(Id, Show)> = names.into_iter().zip(shows).collect();
        let empty = Arc::new(Video::new("tile", TILE, Rate::USUAL));
        let sources: String =
            shows.iter().map(|(id, _)| format!("source_add file={id} id={id}\n")).collect();
        let video = run(&empty, &Around(&shows), &(sources + text)).ok()?.video;
        Some(Arc::new(Self { eye: Eye::new(video), comp: None, shows, near: None }))
    }

    /// This video, or one of its comps, as it is.
    pub fn of(video: Arc<Video>, comp: Option<Id>, shows: Vec<(Id, Show)>) -> Arc<Self> {
        Arc::new(Self { eye: Eye::new(video), comp, shows, near: None })
    }

    /// Shows only a part of it, so many times as large.
    pub fn near(self: Arc<Self>, times: f32, point: [f32; 2]) -> Arc<Self> {
        match Arc::try_unwrap(self) {
            Ok(own) => Arc::new(Self { near: Some((times, point)), ..own }),
            Err(shared) => shared,
        }
    }

    /// Every source of which something is seen at this moment.
    pub fn sources(&self, at: f64) -> Vec<Id> {
        let seen = self.eye.seen(self.comp.as_deref(), at, &());
        let mut all = Vec::new();
        seen.sources(&mut |_, source, _| all.push(source.id.clone()));
        all
    }

    fn draw(&self, hands: &mut Hands, at: f64, size: [u32; 2]) -> Option<Arc<RenderImage>> {
        let video = self.eye.video();
        let seen = self.eye.seen(self.comp.as_deref(), at, &());
        let large = self.near.map_or(size, |(k, _)| size.map(|n| (n as f32 * k).round() as u32));
        let mut files = Of { little: self, kept: &mut hands.kept, rate: video.rate };
        let mut sheet = hands.painter.draw(video, &seen, large, &mut files);
        match self.near {
            None => drawable(size, std::mem::take(&mut sheet.bgra)),
            Some((_, point)) => drawable(size, cut_out(&sheet.bgra, large, size, point)),
        }
    }
}

/// The part of a picture around a point, from 0 to 1.
fn cut_out(all: &[u8], large: [u32; 2], size: [u32; 2], point: [f32; 2]) -> Vec<u8> {
    let from = [0, 1].map(|i| {
        let most = large[i].saturating_sub(size[i]) as f32;
        (point[i] * large[i] as f32 - size[i] as f32 / 2.).clamp(0., most).round() as usize
    });
    let (row, wide) = (large[0] as usize * 4, size[0] as usize * 4);
    let rows = all.chunks_exact(row).skip(from[1]).take(size[1] as usize);
    rows.flat_map(|r| r[from[0] * 4..][..wide].iter().copied()).collect()
}

/// Nothing shines through the pictures of a film; nobody has to know.
impl Files for Little {}

struct Of<'a> {
    little: &'a Little,
    kept: &'a mut Vec<Kept>,
    rate: Rate,
}

/// Which strip, which of its pictures, and the picture.
type Kept = (Arc<Strip>, usize, Arc<Planes>);

impl Pictures for Of<'_> {
    fn picture(&mut self, source: &Arc<Source>, at: f64, _: [f64; 2]) -> Option<Arc<Planes>> {
        let (strip, i) = match &self.little.shows.iter().find(|(id, _)| *id == source.id)?.1 {
            Show::Film(s) => (s, s.shown(ticks::begin(at as i64, self.rate))),
            Show::One(s, i) => (s, *i),
            Show::Evening => return Some(made(0)),
            Show::Night => return Some(made(1)),
            Show::Green => return Some(made(2)),
        };
        if let Some(k) = self.kept.iter().position(|k| Arc::ptr_eq(&k.0, strip) && k.1 == i) {
            let same = self.kept.remove(k);
            let picture = same.2.clone();
            self.kept.push(same);
            return Some(picture);
        }
        let picture = Arc::new(strip.picture(i)?);
        if self.kept.len() >= KEPT {
            self.kept.remove(0);
        }
        self.kept.push((strip.clone(), i, picture.clone()));
        Some(picture)
    }
}

// ----------------------------------------------------- the one who draws

#[derive(Default)]
struct Hands {
    painter: Painter,
    kept: Vec<Kept>,
}

struct Order {
    little: Arc<Little>,
    at: f64,
    size: [u32; 2],
    to: Sender<Arc<RenderImage>>,
}

/// Draws this moment, in pictures from the start of the little video. The
/// picture comes when it is this one's turn; whoever stops waiting takes the
/// order back.
pub(crate) async fn draw(little: Arc<Little>, at: f64, size: [u32; 2]) -> Option<Arc<RenderImage>> {
    static ORDERS: LazyLock<Option<mpsc::Sender<Order>>> = LazyLock::new(|| {
        let (tell, orders) = mpsc::channel::<Order>();
        let work = move || {
            let mut hands = Hands::default();
            for o in orders {
                if !o.to.is_closed()
                    && let Some(image) = o.little.draw(&mut hands, o.at, o.size)
                {
                    let _ = o.to.try_send(image);
                }
            }
        };
        std::thread::Builder::new().name("little pictures".into()).spawn(work).ok()?;
        Some(tell)
    });
    let (to, picture) = async_channel::bounded(1);
    let size = size.map(|n| n.clamp(2, 1_024));
    ORDERS.as_ref()?.send(Order { little, at, size, to }).ok()?;
    picture.recv().await.ok()
}

// ------------------------------------------------ pictures that are made up

type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0., 1.);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn made(which: usize) -> Arc<Planes> {
    static ALL: LazyLock<[Arc<Planes>; 3]> = LazyLock::new(|| {
        let scene = |colour: &dyn Fn(f32, f32) -> Rgb| {
            let [w, h] = MADE;
            let all = (0..w * h).flat_map(|i| {
                let c = colour((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                [c[0] as u8, c[1] as u8, c[2] as u8, 255]
            });
            let pixels = Pixels::Rgba(Cow::Owned(all.collect()));
            Arc::new(Picture { size: MADE, pixels, turn: 0, flip: false }.planes(MADE))
        };
        [scene(&|x, y| lake(x, y, false)), scene(&|x, y| lake(x, y, true)), scene(&green)]
    });
    ALL[which.min(2)].clone()
}

/// Sky, hills and their mirror in the water.
fn lake(x: f32, y: f32, night: bool) -> Rgb {
    const SHORE: f32 = 0.6;
    let (top, low, light, hill, sun): (Rgb, Rgb, Rgb, Rgb, [f32; 2]) = if night {
        ([12., 18., 44.], [52., 74., 122.], [214., 226., 255.], [14., 20., 36.], [0.3, 0.2])
    } else {
        ([58., 48., 104.], [244., 146., 110.], [255., 226., 180.], [40., 30., 54.], [0.64, 0.47])
    };
    let water = y > SHORE;
    // What is seen in the water is a little off, as waves have it.
    let up = if water { SHORE - (y - SHORE) * 1.35 } else { y };
    let x = if water { x + (y * 260.).sin() * 0.004 } else { x };
    let mut c = mix(top, low, (up.max(0.) / SHORE).powf(1.7));
    let far = ((x - sun[0]) * 16. / 9.).hypot(up - sun[1]);
    c = mix(c, light, (-far * 7.).exp() * 0.55);
    if far < 0.036 {
        c = light;
    }
    let wave = |a: f32, b: f32| (x * a + b).sin();
    let back = SHORE - 0.1 - 0.05 * wave(7., 0.6) - 0.03 * wave(17., 2.);
    let front = SHORE - 0.035 - 0.03 * wave(11., 3.) - 0.008 * wave(90., 0.).abs();
    if up > back {
        c = mix(hill, low, 0.42);
    }
    if up > front {
        c = hill;
    }
    if water { mix(c, top, 0.22 + (y - SHORE) * 0.7) } else { c }
}

fn green(x: f32, y: f32) -> Rgb {
    let within = |cx: f32, cy: f32, w: f32, h: f32| ((x - cx) / w).hypot((y - cy) / h) < 1.;
    let head = within(0.5, 0.36, 0.075, 0.17);
    let hair = within(0.5, 0.29, 0.088, 0.17) && y < 0.3;
    if hair {
        [58., 42., 40.]
    } else if head {
        [226., 178., 146.]
    } else if within(0.5, 0.98, 0.2, 0.42) || within(0.5, 0.55, 0.035, 0.1) {
        [214., 120., 86.]
    } else {
        [32., 190., 78.]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(little: &Little, at: f64) -> Vec<u8> {
        let image = little.draw(&mut Hands::default(), at, [96, 54]).unwrap();
        image.as_bytes(0).unwrap().to_vec()
    }

    #[test]
    fn a_tile_shows_what_a_command_does() {
        let plain = Little::tried("clip_add a at=0 length=3s", [Show::Evening]).unwrap();
        let grey = "clip_add a at=0 length=3s saturation=-1";
        let grey = Little::tried(grey, [Show::Evening]).unwrap();
        // How far red and blue are apart.
        let colour = |b: &[u8]| b.chunks(4).map(|p| p[0].abs_diff(p[2])).max().unwrap();
        let (a, b) = (drawn(&plain, 10.0), drawn(&grey, 10.0));
        assert_eq!(a.len(), 96 * 54 * 4);
        assert!(colour(&a) > 60 && colour(&b) < 4, "{} {}", colour(&a), colour(&b));
        // The same moment, the same picture.
        assert_eq!(a, drawn(&plain, 10.0));
    }

    #[test]
    fn from_one_picture_to_the_next() {
        let text = "clip_add a at=0 length=60f\nclip_add b at=60f length=60f\n\
                    transition_add dissolve at=60f length=40f";
        let way = Little::tried(text, [Show::Evening, Show::Night]).unwrap();
        let [a, half, b] = [10.0, 60.0, 100.0].map(|at| drawn(&way, at));
        assert!(a != half && half != b);
        let far = |a: &[u8], b: &[u8]| {
            a.iter().zip(b).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>()
        };
        assert!(far(&a, &half) < far(&a, &b));
    }

    #[test]
    fn a_part_is_cut_out() {
        // Four by three, two by one out of it.
        let all: Vec<u8> = (0..12u8).flat_map(|n| [n; 4]).collect();
        assert_eq!(cut_out(&all, [4, 3], [2, 1], [0.5, 0.5]), [[5u8; 4], [6; 4]].concat());
        assert_eq!(cut_out(&all, [4, 3], [2, 1], [1.0, 1.0]), [[10u8; 4], [11; 4]].concat());
        assert_eq!(cut_out(&all, [4, 3], [2, 1], [0.0, 0.0]), [[0u8; 4], [1; 4]].concat());
    }

    #[test]
    fn nothing_is_drawn_from_a_mistake() {
        assert!(Little::tried("clip_add nowhere at=0", [Show::Night]).is_none());
    }
}
