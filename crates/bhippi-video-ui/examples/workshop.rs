//! The video screens by themselves: quick to build and to try.
//!
//! `cargo run -p bhippi-video-ui --example workshop -- viewer <film> [<copies>]`
//! or `-- wall <folder> [<copies>]`, where a click opens the viewer.
//! `-- line <file> [<copies>]` shows only the timeline of a `.video.json`, or
//! of a text file with commands that make one (into a folder `made` beside it).
//! `-- desk <file> [<copies>]` shows such a video with everything around it.
//!
//! `BHIPPI_SMOKE_SIZE` is the window's size (`900x700`), `BHIPPI_SMOKE_THEME`
//! is `light` or `dark`. `BHIPPI_SMOKE_DO` holds steps for scripted hands
//! (`bhippi_hands`); with them the window closes when they are done, and ends
//! with 1 when one could not be. `wait others` is when somebody else changes
//! the video: the next step of the file `BHIPPI_SMOKE_OTHERS`, which is
//! written like one that makes a video.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use bhippi_hands::Room;
use bhippi_ui::icons::Assets;
use bhippi_ui::theme::{FONT_UI, Theme, active_theme, set_theme_override};
use bhippi_video::{Rate, Video, Who};
use bhippi_video_ui::cut::{Cut, Hands};
use bhippi_video_ui::line::{Line, LineEvent, timeline};
use bhippi_video_ui::{
    Desk, DeskEvent, FilmEvent, FilmView, Studio, StudioEvent, Wall, WallEvent, copies, exports,
};
use gpui::{
    App, Application, AsyncApp, Bounds, Context, Entity, MouseButton, NavigationDirection,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, size,
};

struct Workshop {
    copies: PathBuf,
    wall: Option<Entity<Wall>>,
    film: Option<Entity<FilmView>>,
    line: Option<Entity<Line>>,
    desk: Option<Entity<Desk>>,
    studio: Option<Entity<Studio>>,
    /// What others will do.
    others: VecDeque<(Who, String)>,
}

impl Workshop {
    fn new(screen: &str, path: PathBuf, copies: PathBuf, cx: &mut Context<Self>) -> Self {
        let others = std::env::var("BHIPPI_SMOKE_OTHERS").unwrap_or_default();
        let others = std::fs::read_to_string(others).unwrap_or_default();
        let others = blocks(&others).into();
        let mut this =
            Self { copies, wall: None, film: None, line: None, desk: None, studio: None, others };
        if screen == "studio" {
            let studio = cx.new(|cx| Studio::new(path, this.copies.clone(), cx));
            cx.subscribe(&studio, |_, studio, event: &StudioEvent, cx| {
                println!("TOLD {event:?} {:?}", studio.read(cx).shown(cx));
                cx.notify();
            })
            .detach();
            cx.observe(&studio, |_, _, cx| cx.notify()).detach();
            studio.update(cx, |studio, cx| studio.take_keys(cx));
            this.studio = Some(studio);
            return this;
        }
        if screen == "desk" {
            let cut = cut_from(&path, &this.copies, cx);
            let desk = cx.new(|cx| Desk::new(cut, cx));
            cx.subscribe(&desk, |_, _, event: &DeskEvent, _| match event {
                DeskEvent::Full(on) => println!("TOLD full {on}"),
                DeskEvent::Ask(id) => println!("TOLD ask {id}"),
                DeskEvent::Notes { ids, send } => {
                    println!("TOLD notes {} send {send}", ids.join(" "));
                }
                DeskEvent::Wall => println!("TOLD wall"),
                DeskEvent::Loud => println!("TOLD loud"),
                DeskEvent::Kept => println!("TOLD kept"),
                DeskEvent::Saved(path) => println!("TOLD saved {}", path.display()),
            })
            .detach();
            desk.update(cx, |desk, cx| desk.take_keys(cx));
            this.desk = Some(desk);
            return this;
        }
        if screen == "line" {
            let cut = cut_from(&path, &this.copies, cx);
            let line = cx.new(|cx| Line::new(cut, cx));
            cx.subscribe(&line, |_, line, event: &LineEvent, cx| match event {
                LineEvent::Seek { at, .. } => {
                    line.update(cx, |line, cx| line.go(*at as f64, false, cx));
                    cx.notify();
                }
                LineEvent::Say(text) => println!("SAID {text}"),
                _ => {}
            })
            .detach();
            this.line = Some(line);
            return this;
        }
        if screen == "viewer" {
            this.open(path, cx);
            return this;
        }
        let wall = cx.new(|cx| Wall::new(path, this.copies.clone(), cx));
        cx.subscribe(&wall, |this, _, event: &WallEvent, cx| {
            println!("TOLD {event:?}");
            if let WallEvent::Open(path) = event {
                this.open(path.clone(), cx);
            }
        })
        .detach();
        wall.update(cx, |wall, cx| wall.take_keys(cx));
        this.wall = Some(wall);
        this
    }

    fn shown_desk(&self, cx: &App) -> Option<Entity<Desk>> {
        let inside = self.studio.as_ref().and_then(|s| s.read(cx).desk().cloned());
        self.desk.clone().or(inside)
    }

    fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let film = cx.new(|cx| FilmView::new(path, self.copies.clone(), cx));
        cx.subscribe(&film, |_, _, event: &FilmEvent, _| println!("TOLD {event:?}")).detach();
        film.update(cx, |film, cx| film.take_keys(cx));
        self.film = Some(film);
        cx.notify();
    }
}

impl Render for Workshop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        div()
            .size_full()
            .bg(theme.bg)
            .font_family(FONT_UI)
            .text_color(theme.text)
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.film = None;
                    cx.notify();
                }),
            )
            .when_some(self.desk.clone(), |d, desk| {
                let head = desk.update(cx, |desk, cx| desk.head(&theme, cx));
                d.flex()
                    .flex_col()
                    .child(div().flex_none().h(px(44.)).px(px(12.)).child(head))
                    .child(div().flex_1().min_h_0().child(desk))
            })
            .when_some(self.studio.clone(), |d, studio| {
                let head = studio.update(cx, |studio, cx| studio.head(&theme, cx));
                let head = head.unwrap_or_else(|| div().child("Videos").into_any_element());
                let row = div().flex_none().h(px(44.)).px(px(12.)).flex().items_center();
                d.flex()
                    .flex_col()
                    .child(row.child(div().size_full().flex().items_center().child(head)))
                    .child(div().flex_1().min_h_0().child(studio))
            })
            .map(|d| match (&self.film, &self.wall, &self.line) {
                (Some(film), ..) => d.child(film.clone()),
                (None, Some(wall), _) => d.child(wall.clone()),
                (None, None, Some(line)) => d.pt(px(40.)).child(timeline(line)),
                _ => d,
            })
    }
}

/// The video in this file, or the one its commands make.
fn cut_from(path: &Path, copies: &Path, cx: &mut App) -> Entity<Cut> {
    if path.extension().is_none_or(|e| e != "txt") {
        return Cut::open(path, copies.into(), cx);
    }
    let text = std::fs::read_to_string(path).expect("the commands");
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let base = path.parent().unwrap_or(path).to_path_buf();
    let to = base.join("made").join(format!("{name}.video.json"));
    let _ = std::fs::remove_dir_all(base.join("made"));
    std::fs::create_dir_all(base.join("made")).expect("a folder");
    let files = text.lines().filter_map(|l| l.split_once("source_add file=")?.1.split(' ').next());
    let files: Vec<PathBuf> = files.map(|f| base.join(f)).collect();
    // The files are named from where the commands are.
    let text = text.replace("source_add file=", "source_add file=../");
    let video = Video::new(&name, [1920, 1080], Rate::USUAL);
    let cut = Cut::fresh(&to, video, copies.into(), cx);
    cut.update(cx, |cut, cx| {
        let known = cut.know(files, cx);
        cx.spawn(async move |this, cx| {
            for (path, why) in known.await {
                println!("{} {why}", path.display());
            }
            let _ = this.update(cx, |cut, cx| {
                for (who, text) in blocks(&text) {
                    let done = match text.strip_prefix("go ").and_then(|n| n.trim().parse().ok()) {
                        Some(step) => cut.go(step, &who, cx).map(|_| ()),
                        None => cut.run(&who, &Hands::default(), &text, None, cx).map(|_| ()),
                    };
                    if let Err(why) = done {
                        println!("{} {}", why.location, why.message);
                    }
                }
            });
        })
        .detach();
    });
    cut
}

/// Each of them is one step. A line `@venus` begins one that Venus does, `@`
/// one that is done by hand. `go 3` shows the video as it was after step 3.
fn blocks(text: &str) -> Vec<(Who, String)> {
    let mut all = vec![(Who::you(), String::new())];
    for line in text.lines() {
        let Some(name) = line.strip_prefix('@') else {
            let (_, last) = all.last_mut().expect("there is one");
            last.push_str(line);
            last.push('\n');
            continue;
        };
        let who = match name.trim() {
            "" => Who::you(),
            name => Who::new(&format!("chat-1/{}", name.to_lowercase()), name),
        };
        all.push((who, String::new()));
    }
    all.retain(|(_, text)| !text.trim().is_empty());
    all
}

struct Shown(WindowHandle<Workshop>);

impl Shown {
    fn film<T>(&self, cx: &mut AsyncApp, ask: impl Fn(&FilmView) -> T) -> Option<T> {
        let ask = |w: &mut Workshop, _: &mut Window, cx: &mut Context<Workshop>| {
            let inside = w.studio.as_ref().and_then(|s| s.read(cx).film().cloned());
            w.film.clone().or(inside).map(|f| ask(f.read(cx)))
        };
        self.0.update(cx, ask).ok()?
    }

    fn wall<T>(&self, cx: &mut AsyncApp, ask: impl Fn(&Wall) -> T) -> Option<T> {
        let ask = |w: &mut Workshop, _: &mut Window, cx: &mut Context<Workshop>| {
            let inside = w.studio.as_ref().map(|s| s.read(cx).wall().clone());
            w.wall.clone().or(inside).map(|f| ask(f.read(cx)))
        };
        self.0.update(cx, ask).ok()?
    }
}

impl Shown {
    /// Somebody else does the next of their steps.
    fn others(&self, cx: &mut AsyncApp) -> Option<bool> {
        let next = |w: &mut Workshop, _: &mut Window, cx: &mut Context<Workshop>| {
            let (who, text) = w.others.pop_front()?;
            let cut = w.shown_desk(cx)?.read(cx).cut().clone();
            let done = cut.update(cx, |cut, cx| cut.run(&who, &Hands::default(), &text, None, cx));
            if let Err(why) = &done {
                println!("{} {}", why.location, why.message);
            }
            Some(done.is_ok())
        };
        self.0.update(cx, next).ok()?
    }

    fn desk<T>(&self, cx: &mut AsyncApp, ask: impl Fn(&Desk, &App) -> T) -> Option<T> {
        self.0.update(cx, |w, _, cx| w.shown_desk(cx).map(|d| ask(d.read(cx), cx))).ok()?
    }
}

impl Room for Shown {
    fn there(&self, what: &str, cx: &mut AsyncApp) -> Option<bool> {
        let line = self.0.update(cx, |w, _, cx| Some(w.line.as_ref()?.read(cx).is_whole(cx)));
        if let (Ok(Some(whole)), "line") = (line, what) {
            return Some(whole);
        }
        if what == "wall" {
            return self.wall(cx, Wall::is_whole);
        }
        if what == "others" {
            return self.others(cx);
        }
        // Files are being made, and all of them are ready.
        if ["makes", "made"].contains(&what) {
            return Some(exports::is_busy() == (what == "makes"));
        }
        if let Some(desk) = self.desk(cx, |d, cx| d.there(what, cx)) {
            return desk;
        }
        self.film(cx, |f| f.there(what))?
    }

    fn state(&self, cx: &mut AsyncApp) -> String {
        if let Some(desk) = self.desk(cx, Desk::state) {
            return desk;
        }
        let film = self.film(cx, FilmView::state);
        film.or_else(|| self.wall(cx, Wall::state)).unwrap_or_default()
    }
}

fn main() {
    // This program is also its own player and maker of copies.
    if let Some(code) = bhippi_video_ui::run_if_asked() {
        std::process::exit(code);
    }
    let mut args = std::env::args_os().skip(1);
    let (screen, path) = (args.next(), args.next().map(PathBuf::from));
    let screen = screen.as_deref().and_then(|s| s.to_str());
    const SCREENS: [&str; 5] = ["viewer", "wall", "line", "desk", "studio"];
    let (Some(screen), Some(path)) = (screen.filter(|s| SCREENS.contains(s)), path) else {
        eprintln!("workshop viewer <film> | wall|studio <folder> | line|desk <file> [<copies>]");
        std::process::exit(2);
    };
    let screen = screen.to_string();
    let whole = ["wall", "studio"].contains(&&*screen);
    let folder = if whole { &path } else { path.parent().unwrap_or(&path) };
    let beside = || copies::folder(folder);
    let copies = args.next().map_or_else(beside, PathBuf::from);
    exports::set_notes(&copies);
    let var = |name: &str| std::env::var(name).ok();
    let wide = var("BHIPPI_SMOKE_SIZE").and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    let (w, h) = wide.unwrap_or((1_040., 700.));
    let light = var("BHIPPI_SMOKE_THEME").is_some_and(|t| t == "light");
    let steps = var("BHIPPI_SMOKE_DO");

    Application::new().with_assets(Assets).run(move |cx: &mut App| {
        bhippi_ui::init(cx);
        bhippi_editor::keys::init(cx);
        set_theme_override(Some(if light { Theme::light() } else { Theme::dark() }), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(w), px(h)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Bhippi video workshop".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            // Somebody may be typing something else while this is tried.
            focus: steps.is_none(),
            ..Default::default()
        };
        let window =
            cx.open_window(options, |_, cx| cx.new(|cx| Workshop::new(&screen, path, copies, cx)));
        let window = window.expect("a window");
        let Some(steps) = steps else {
            cx.on_window_closed(|cx| cx.quit()).detach();
            return;
        };
        cx.spawn(async move |cx| {
            let done = bhippi_hands::run(&steps, window.into(), &Shown(window), cx).await;
            println!("DONE {done}");
            std::process::exit(i32::from(!done));
        })
        .detach();
    });
}
