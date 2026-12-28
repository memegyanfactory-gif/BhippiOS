//! The window for exports (`docs/video-plan.md` §15): which shapes, how large
//! and how good, and which kind of file. Every shape shows the picture the
//! needle stands on as it will be in it.

mod draw;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bhippi_film::export::{File, Format, Offer, Quality, SIDES, Subtitles, weigh};
use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_video::seen::same_shape;
use bhippi_video::{Id, NoWorld, Video, run};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, Pixels, RenderImage, ScrollHandle, Subscription, Task, Window,
};

use crate::cut::{Cut, CutEvent};
use crate::desk::shapes::read_shape;
use crate::exports::{self, Wish};
use crate::little::{Little, Show, draw as draw_little};

/// The pictures are drawn anew so long after the last change.
const SETTLES: Duration = Duration::from_millis(250);
/// The shorter sides there are to choose from.
const USUAL: [u32; 3] = [720, 1080, 2160];
/// Up to so many megabytes, until somebody says otherwise.
const MOST: f64 = 25.;

pub(crate) enum SheetEvent {
    Close,
    /// An export was begun.
    Started,
    /// Files of the video are missing: look for them.
    Find,
}

/// A video as it was drawn, and what was seen then of each of its films.
type Drawn = (Arc<Video>, Vec<(Id, Show)>);

/// One shape a file can have.
struct Shape {
    name: &'static str,
    /// At its usual size. `exact`: it has no other.
    size: [u32; 2],
    exact: bool,
    on: bool,
    picture: Option<Arc<RenderImage>>,
    draws: Option<Task<()>>,
}

impl Shape {
    fn new(name: &'static str, size: [u32; 2]) -> Self {
        Self { name, size, exact: false, on: false, picture: None, draws: None }
    }

    /// With this shorter side.
    fn sized(&self, side: u32) -> [u32; 2] {
        let short = self.size[0].min(self.size[1]).max(1);
        if self.exact || short == side {
            return self.size;
        }
        let k = f64::from(side) / f64::from(short);
        self.size.map(|n| {
            let even = (f64::from(n) * k / 2.0).round() as u32 * 2;
            even.clamp(SIDES[0], SIDES[1])
        })
    }
}

/// The shapes that are offered for a video of this size. Its own is chosen.
fn shapes(own: [u32; 2]) -> Vec<Shape> {
    let mut all: Vec<Shape> = [
        ("Wide", [1920, 1080]),
        ("Phone", [1080, 1920]),
        ("Square", [1080, 1080]),
        ("Feed", [1080, 1350]),
        ("Cinema", [2560, 1080]),
    ]
    .map(|(name, size)| Shape::new(name, size))
    .into();
    match all.iter_mut().find(|s| same_shape(s.size, own)) {
        // Of two sizes with nearly the same shape the video's own counts.
        Some(same) => (same.size, same.on) = (own, true),
        None => all.insert(0, Shape { on: true, ..Shape::new("This video", own) }),
    }
    all
}

/// The shorter sides to choose from, with the video's own among them.
fn sides(own: u32) -> Vec<u32> {
    let mut all = USUAL.to_vec();
    if !all.contains(&own) {
        all.push(own);
        all.sort_unstable();
    }
    all
}

pub(crate) struct Sheet {
    cut: Entity<Cut>,
    /// The moment on the main timeline its pictures show.
    at: i64,
    /// What is marked there.
    range: Option<[i64; 2]>,
    /// A comp is open: somebody may think only that one is exported.
    in_comp: bool,

    wish: Wish,
    /// The shorter side of what comes out.
    side: u32,
    shapes: Vec<Shape>,
    /// What this PC can make. None: nobody knows yet.
    offers: Option<Vec<Offer>>,
    /// The other kinds of files are shown. `shut`: the press that is going on
    /// has closed them.
    others: bool,
    shut: bool,
    /// The kind of file that the pointer is on in that list.
    points: Option<Format>,
    any: Entity<TextInput>,
    wrong: bool,
    limit: Entity<TextInput>,
    /// About so many bytes, and ready in so long.
    guess: (u64, Option<Duration>),

    /// For how many pixels a point the pictures were drawn.
    scale: f32,
    /// The video and the films that were drawn last.
    drawn: Option<Drawn>,
    settles: Option<Task<()>>,
    old: Vec<Arc<RenderImage>>,
    since: Instant,
    scroll: ScrollHandle,
    /// Where the kinds of files are in the window.
    kinds_at: Rc<Cell<Bounds<Pixels>>>,
    /// How round the pane under it is.
    corners: [f32; 4],
    focus: FocusHandle,
    keys: bool,
    _watch: [Subscription; 3],
    _finds: Option<Task<()>>,
}

impl EventEmitter<SheetEvent> for Sheet {}

impl Focusable for Sheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Sheet {
    pub fn new(
        cut: Entity<Cut>,
        at: i64,
        range: Option<[i64; 2]>,
        in_comp: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = |hint: &str, cx: &mut Context<Self>| {
            let hint = hint.to_string();
            cx.new(|cx| {
                let mut field = TextInput::new(cx);
                field.set_placeholder(hint, cx);
                field.set_max_lines(1, cx);
                field.set_compact(true);
                field
            })
        };
        let (any, limit) = (field("19:6", cx), field("25", cx));
        let wish = exports::last();
        if let Quality::Under(mb) = wish.quality {
            limit.update(cx, |field, cx| field.set_text(number(mb), cx));
        }
        let watch = [
            cx.subscribe(&any, |this, _, e: &TextInputEvent, cx| match e {
                TextInputEvent::Submit(_) => this.add_shape(cx),
                _ => {
                    this.wrong = false;
                    cx.notify();
                }
            }),
            cx.subscribe(&limit, |this, _, e: &TextInputEvent, cx| match e {
                TextInputEvent::Submit(_) => this.start(cx),
                _ => this.set_quality(Quality::Under(this.typed_limit(cx)), cx),
            }),
            cx.subscribe(&cut, |this, _, e: &CutEvent, cx| {
                if !matches!(e, CutEvent::Said) {
                    this.settle(cx);
                }
            }),
        ];
        cx.on_release(|this, cx| {
            let all = this.shapes.drain(..).filter_map(|s| s.picture);
            all.chain(this.old.drain(..)).for_each(|i| cx.drop_image(i, None));
        })
        .detach();
        let offers = exports::can();
        let finds = offers.is_none().then(|| {
            cx.spawn(async move |this, cx| {
                let offers = exports::find_out().await;
                let _ = this.update(cx, |this, cx| {
                    this.offers = Some(offers);
                    this.fit_format(cx);
                });
            })
        });
        let own = cut.read(cx).video().size;
        let mut this = Self {
            cut,
            at,
            range,
            in_comp,
            wish,
            side: own[0].min(own[1]),
            shapes: shapes(own),
            offers,
            others: false,
            shut: false,
            points: None,
            any,
            wrong: false,
            limit,
            guess: (0, None),
            scale: 0.,
            settles: None,
            drawn: None,
            old: Vec::new(),
            since: Instant::now(),
            scroll: ScrollHandle::new(),
            kinds_at: Rc::default(),
            corners: [0.; 4],
            focus: cx.focus_handle(),
            keys: true,
            _watch: watch,
            _finds: finds,
        };
        this.fit_format(cx);
        this
    }

    /// How round the pane under it is: at the top left, the top right, the
    /// bottom right and the bottom left.
    pub fn set_corners(&mut self, corners: [f32; 4], cx: &mut Context<Self>) {
        self.corners = corners;
        cx.notify();
    }

    /// For trials: every shape has its picture, and it is known what can be
    /// made.
    pub fn is_whole(&self) -> bool {
        self.offers.is_some() && self.shapes.iter().all(|s| s.picture.is_some())
    }

    // ------------------------------------------------------ what is wanted

    fn can(&self, format: Format) -> Option<&Offer> {
        self.offers.as_ref()?.iter().find(|o| o.format == format)
    }

    /// What was wanted last time may not be possible any more.
    fn fit_format(&mut self, cx: &mut Context<Self>) {
        if self.offers.is_some() && self.can(self.wish.format).is_none() {
            self.wish.format = Format::H264;
        }
        self.count(cx);
    }

    fn set(&mut self, change: impl FnOnce(&mut Wish), cx: &mut Context<Self>) {
        let subtitles = self.wish.subtitles;
        change(&mut self.wish);
        if subtitles != self.wish.subtitles {
            self.draw_all(cx);
        }
        self.count(cx);
    }

    fn set_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        self.set(|wish| wish.quality = quality, cx);
    }

    fn typed_limit(&self, cx: &App) -> f64 {
        let text = self.limit.read(cx).text().trim().replace(',', ".");
        text.parse::<f64>().ok().filter(|mb| mb.is_finite() && *mb >= 0.1).unwrap_or(MOST)
    }

    fn set_side(&mut self, side: u32, cx: &mut Context<Self>) {
        self.side = side;
        self.count(cx);
    }

    fn switch(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(shape) = self.shapes.get_mut(i) {
            shape.on = !shape.on;
            self.count(cx);
        }
    }

    /// Any ratio or size somebody typed.
    fn add_shape(&mut self, cx: &mut Context<Self>) {
        let text = self.any.read(cx).text().to_string();
        let Some(size) = read_shape(&text) else {
            self.wrong = true;
            return cx.notify();
        };
        // `1080x1350` is meant exactly so, `4:5` in any size.
        let exact = !text.contains([':', '/']) && text.trim().parse::<f64>().is_err();
        let same = |s: &&mut Shape| {
            if exact { s.sized(self.side) == size } else { same_shape(s.size, size) }
        };
        match self.shapes.iter_mut().find(same) {
            Some(same) => same.on = true,
            None => {
                self.shapes.push(Shape { on: true, exact, ..Shape::new("Your shape", size) });
                self.draw_one(self.shapes.len() - 1, cx);
            }
        }
        self.any.update(cx, |field, cx| field.clear(cx));
        self.wrong = false;
        self.count(cx);
    }

    /// The sizes that are chosen.
    fn sizes(&self) -> Vec<[u32; 2]> {
        let on = self.shapes.iter().filter(|s| s.on);
        let mut all: Vec<[u32; 2]> = Vec::new();
        for size in on.map(|s| s.sized(self.side)) {
            if !all.contains(&size) {
                all.push(size);
            }
        }
        all
    }

    fn files(&self, video: &Video) -> Vec<File> {
        let mut sizes = self.sizes();
        if !self.wish.format.has_picture() {
            sizes = vec![video.size];
        }
        sizes.into_iter().map(|s| self.wish.file(video, s, PathBuf::new())).collect()
    }

    /// Something else is wanted now: how large and how long will that be?
    fn count(&mut self, cx: &mut Context<Self>) {
        let video = self.cut.read(cx).video();
        let files = self.files(video);
        let weight = files.iter().map(|f| weigh(f, video)).sum();
        self.guess = (weight, exports::ready_in(video, &files));
        cx.notify();
    }

    /// Why nothing can be exported now. True: something is wrong.
    fn trouble(&self, cx: &App) -> Option<(String, bool)> {
        let cut = self.cut.read(cx);
        let files = |n: usize| if n == 1 { "1 file is".into() } else { format!("{n} files are") };
        let [missing, unfit] = cut.lost().map(|all| all.len());
        match () {
            () if cut.video().main.end() == 0 => {
                Some(("There is nothing on the timeline yet".into(), false))
            }
            () if missing > 0 => Some((format!("{} missing", files(missing)), true)),
            () if unfit > 0 => Some((format!("{} of no use", files(unfit)), true)),
            () if self.wish.format.has_picture() && self.sizes().is_empty() => {
                Some(("Choose a shape".into(), false))
            }
            () => None,
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.trouble(cx).is_some() {
            return;
        }
        let mut sizes = self.sizes();
        let cut = self.cut.read(cx);
        if !self.wish.format.has_picture() {
            sizes = vec![cut.video().size];
        }
        exports::start(cut, &sizes, &self.wish);
        cx.emit(SheetEvent::Started);
    }

    // -------------------------------------------------------- its pictures

    /// Somebody else has changed the video while this is open, or there is
    /// more to see of its films. That may be said many times a second for as
    /// long as they are copied: the first word counts, not the last one.
    fn settle(&mut self, cx: &mut Context<Self>) {
        if self.settles.is_some() {
            return;
        }
        self.settles = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLES).await;
            let _ = this.update(cx, |this, cx| {
                this.settles = None;
                if this.looks_other(cx) {
                    this.draw_all(cx);
                }
                this.count(cx);
            });
        }));
    }

    /// Whether the video or its films are not the ones that were drawn.
    fn looks_other(&self, cx: &App) -> bool {
        let cut = self.cut.read(cx);
        let Some((video, films)) = &self.drawn else { return true };
        let now = shows(cut);
        let same = |((a, was), (b, is)): (&(Id, Show), &(Id, Show))| a == b && was.is(is);
        !Arc::ptr_eq(video, cut.video())
            || films.len() != now.len()
            || !films.iter().zip(&now).all(same)
    }

    fn draw_all(&mut self, cx: &mut Context<Self>) {
        (0..self.shapes.len()).for_each(|i| self.draw_one(i, cx));
        let cut = self.cut.read(cx);
        self.drawn = (self.scale != 0.).then(|| (cut.video().clone(), shows(cut)));
    }

    /// Draws the picture of one shape, away from the thread that paints.
    fn draw_one(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.scale == 0. {
            // The first time it is shown says how sharp they have to be.
            return;
        }
        let cut = self.cut.read(cx);
        let (video, shows, at) = (cut.video().clone(), shows(cut), self.at);
        let size = self.shapes[i].size;
        let room = draw::tile(size).map(|n| (n * self.scale).round() as u32);
        let quiet = self.wish.subtitles != Subtitles::Picture;
        let little = Little::of(shaped(video, size, quiet), None, shows);
        // Black where a film will be in a moment would look like a mistake.
        if little.sources(at as f64).iter().any(|id| comes(cut, id)) {
            return;
        }
        let work = cx.background_spawn(async move { draw_little(little, at as f64, room).await });
        self.shapes[i].draws = Some(cx.spawn(async move |this, cx| {
            let image = work.await;
            let _ = this.update(cx, |this, cx| {
                let was = std::mem::replace(&mut this.shapes[i].picture, image);
                this.old.extend(was);
                this.shapes[i].draws = None;
                cx.notify();
            });
        }));
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" if self.others => self.others = false,
            "escape" => cx.emit(SheetEvent::Close),
            "enter" if self.focus.is_focused(window) => self.start(cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// `25`, `9.5`.
fn number(n: f64) -> String {
    format!("{}", (n * 10.0).round() / 10.0)
}

/// What every film of a video shows, as sharp as its copy is.
fn shows(cut: &Cut) -> Vec<(Id, Show)> {
    let show = |id: &Id| {
        let reel = &cut.footage(id)?.reel;
        let strip = reel.all.as_ref().or(reel.look.as_ref())?;
        Some((id.clone(), Show::Film(strip.clone())))
    };
    cut.video().sources.iter().filter_map(|s| show(&s.id)).collect()
}

/// Nothing can be shown of this film yet, but soon.
fn comes(cut: &Cut, id: &Id) -> bool {
    cut.footage(id).is_none_or(|f| {
        let nothing = f.reel.all.is_none() && f.reel.look.is_none();
        nothing && !f.missing && f.why().is_none()
    })
}

/// The video in another shape, as the engine makes it for a file.
fn shaped(video: Arc<Video>, size: [u32; 2], quiet: bool) -> Arc<Video> {
    // What does not work leaves the picture only a little less right.
    let with = |video: Arc<Video>, text: &str| match run(&video, &NoWorld, text) {
        Ok(done) => done.video,
        Err(_) => video,
    };
    let mut video = video;
    if !same_shape(size, video.size) {
        video = with(video, &format!("frame_to shape={}x{}", size[0], size[1]));
    }
    if quiet {
        video = with(video, "track_set track=subtitles hidden=true");
    }
    video
}

#[cfg(test)]
mod tests {
    use bhippi_video::Rate;

    use super::*;

    #[test]
    fn the_video_itself_is_chosen_at_first() {
        let on = |own: [u32; 2]| {
            let all = shapes(own);
            let on: Vec<_> = all.iter().filter(|s| s.on).map(|s| (s.name, s.size)).collect();
            assert_eq!(on.len(), 1);
            (on[0], all.len())
        };
        assert_eq!(on([1920, 1080]), (("Wide", [1920, 1080]), 5));
        assert_eq!(on([3840, 2160]), (("Wide", [3840, 2160]), 5));
        assert_eq!(on([1440, 960]), (("This video", [1440, 960]), 6));
    }

    #[test]
    fn every_shape_comes_in_every_size() {
        let phone = Shape::new("Phone", [1080, 1920]);
        assert_eq!(
            [720, 1080, 2160].map(|s| phone.sized(s)),
            [[720, 1280], [1080, 1920], [2160, 3840]]
        );
        let own = Shape::new("This video", [1440, 960]);
        assert_eq!([720, 960].map(|s| own.sized(s)), [[1080, 720], [1440, 960]]);
        let exact = Shape { exact: true, ..Shape::new("Your shape", [1000, 700]) };
        assert_eq!(exact.sized(2160), [1000, 700]);
        assert_eq!(sides(1080), [720, 1080, 2160]);
        assert_eq!(sides(960), [720, 960, 1080, 2160]);
    }

    #[test]
    fn a_shape_shows_what_the_file_will_show() {
        let video = Arc::new(Video::new("t", [1920, 1080], Rate::USUAL));
        let words = "subtitle_add text=\"Hello there\" at=0 length=2s";
        let video = run(&video, &NoWorld, words).expect("a subtitle").video;
        let phone = shaped(video.clone(), [1080, 1920], true);
        assert_eq!((phone.size, phone.subtitles.as_str()), ([1080, 1920], "big"));
        let hidden = phone.main.tracks.iter().filter(|t| t.head.hidden).count();
        assert!(hidden > 0, "its subtitles are away");
        assert!(Arc::ptr_eq(&shaped(video.clone(), [960, 540], false), &video));
    }

    #[test]
    fn a_limit_is_written_as_it_was_typed() {
        assert_eq!([25.0, 9.5, 0.1].map(number), ["25", "9.5", "0.1"]);
    }
}
