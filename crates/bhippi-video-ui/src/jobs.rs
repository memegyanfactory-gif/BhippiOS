//! Exports on their way, and what became of them: cards in a corner of the
//! pane (`docs/video-plan.md` §15). Those that are over go by themselves once
//! somebody could read them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bhippi_film::export::{Done, File, Format, State};
use bhippi_ui::icons::{Icon, icon};
use bhippi_ui::kit::{Ellipsis as _, icon_button_sm, outline_button, tooltip};
use bhippi_ui::theme::{
    RADIUS_LG, SPACE_MD, SPACE_SM, TEXT_META, TEXT_UI, Theme, active_theme, mix,
};
use bhippi_ui::{layer, outside};
use gpui::{
    AnyElement, AnyView, Context, Div, EventEmitter, FontWeight, IntoElement, Render, Rgba,
    SharedString, Task, Window, div, prelude::*, px, relative,
};

use crate::desk::shapes::outline;
use crate::exports::{self, Job, short, takes};
use crate::parts::lifted;
use crate::wall::is_shown;
use crate::{is_sound, words};

/// How wide a card is, and how far from the corner.
const WIDE: f32 = 326.;
pub(crate) const AWAY: f32 = 12.;
/// So many are shown; the others are counted.
const MOST: usize = 3;
/// So long one stays after it was done, was stopped, or did not work.
const STAYS: [u64; 3] = [16, 5, 24];
/// And so long after the mouse has left it.
const LEFT: Duration = Duration::from_secs(4);
/// So wide is what stands before a file: its shape.
const SIGN: f32 = 22.;

pub(crate) enum JobsEvent {
    /// Files came out of one.
    Made,
    /// Play this one.
    Watch(PathBuf),
    /// Show it among all the others.
    Show(PathBuf),
}

pub(crate) struct Jobs {
    folder: PathBuf,
    /// The mouse is on this one.
    over: Option<u64>,
    /// When those that are over go by themselves.
    goes: HashMap<u64, Instant>,
    /// Those whose end was told.
    told: HashSet<u64>,
    /// Those that were over when somebody began to look at a film: they would
    /// only cover it.
    aside: HashSet<u64>,
    clock: Option<Task<()>>,
    _hears: Task<()>,
}

impl EventEmitter<JobsEvent> for Jobs {}

impl Jobs {
    /// Those of all videos in this folder.
    pub fn new(folder: PathBuf, cx: &mut Context<Self>) -> Self {
        let news = exports::watch();
        let hears = cx.spawn(async move |this, cx| {
            while let Ok(id) = news.recv().await {
                if this.update(cx, |this, cx| this.news(id, cx)).is_err() {
                    return;
                }
            }
        });
        Self {
            folder,
            over: None,
            goes: HashMap::new(),
            told: HashSet::new(),
            aside: HashSet::new(),
            clock: None,
            _hears: hears,
        }
    }

    fn news(&mut self, id: u64, cx: &mut Context<Self>) {
        let over = exports::get(id).is_some_and(|one| one.state.over());
        if !over {
            self.told.remove(&id);
            self.goes.remove(&id);
            self.aside.remove(&id);
        } else if self.told.insert(id) {
            cx.emit(JobsEvent::Made);
        }
        cx.notify();
    }

    /// What is over makes room while a film is looked at, and comes back
    /// after it.
    pub fn step_aside(&mut self, on: bool, cx: &mut Context<Self>) {
        for id in self.aside.drain() {
            let at = self.goes.entry(id).or_insert_with(Instant::now);
            *at = (*at).max(Instant::now() + LEFT);
        }
        if on {
            let over = exports::jobs(&self.folder).into_iter().filter(|j| j.one.state.over());
            self.aside.extend(over.map(|j| j.one.id));
        }
        self.over = None;
        cx.notify();
    }

    /// Those that are over and were seen long enough go.
    fn count_down(&mut self, cx: &mut Context<Self>) {
        if self.clock.is_some() || self.goes.is_empty() {
            return;
        }
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                let over = this.update(cx, |this, cx| {
                    let (now, held) = (Instant::now(), this.over);
                    let gone = |(id, at): (&u64, &Instant)| {
                        let kept = held == Some(*id) || this.aside.contains(id);
                        (*at <= now && !kept).then_some(*id)
                    };
                    let gone: Vec<u64> = this.goes.iter().filter_map(gone).collect();
                    for id in &gone {
                        this.away(*id, cx);
                    }
                    if this.goes.is_empty() {
                        this.clock = None;
                    }
                    this.goes.is_empty()
                });
                if over.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn away(&mut self, id: u64, cx: &mut Context<Self>) {
        self.goes.remove(&id);
        self.over = self.over.filter(|o| *o != id);
        exports::put_away(id);
        cx.notify();
    }

    fn card(&self, job: &Job, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = job.one.id;
        let name = |key: &str| SharedString::from(format!("{key}-{id}"));
        let video = &job.name;
        let done: Vec<&Done> = job.one.files.iter().flatten().flatten().collect();
        let title = match &job.one.state {
            State::Waiting => format!("{video} is next"),
            State::Working(_) => format!("Exporting {video}"),
            State::Paused(_) => format!("{video} waits"),
            State::Done => ready(&job.one.order.files),
            State::Stopped => "Export stopped".into(),
            State::Failed(_) => "The export did not work".into(),
        };
        let over = job.one.state.over();
        let cross = icon_button_sm(name("video-job-cross"), Icon::Close, theme)
            .tooltip(tooltip(if over { "Close" } else { "Stop" }))
            .on_click(cx.listener(
                move |this, _, _, cx| {
                    if over { this.away(id, cx) } else { exports::stop(id) }
                },
            ));
        let sign = match job.one.state {
            State::Done => Some((Icon::Check, theme.accent_green)),
            State::Failed(_) => Some((Icon::AlertTriangle, theme.warn)),
            _ => None,
        };
        let head = div()
            .flex()
            .items_center()
            .min_h(px(26.))
            .mr(px(-6.))
            .gap(px(SPACE_SM))
            .children(sign.map(|(g, ink)| icon(g).flex_none().size(px(15.)).text_color(ink)))
            .child(
                div().flex_1().min_w_0().ellipsis().font_weight(FontWeight::SEMIBOLD).child(title),
            )
            .child(cross);
        let stopped = matches!(job.one.state, State::Stopped);
        let rows = (!stopped || !done.is_empty()).then(|| self.files(job, theme, cx));
        let text = match &job.one.state {
            State::Stopped => Some("What was finished is kept and used next time.".to_string()),
            State::Failed(why) => Some(format!("{} {}", why.message, why.fix)),
            _ => None,
        };
        let text = text.map(|t| {
            div().text_size(px(12.5)).line_height(px(18.)).text_color(theme.text_muted).child(t)
        });
        let facts = matches!(job.one.state, State::Done).then(|| facts(&done, job.took, theme));
        let mut buttons = Vec::new();
        if let Some(first) = done.first().filter(|_| over) {
            // Sounds and single pictures are not among the videos.
            let shown = is_shown(&first.path, || first.bytes);
            let label = if shown { "Show in Files" } else { "Show in folder" };
            let first = first.path.clone();
            buttons.push(
                outline_button(name("video-job-show"), Some(Icon::FolderOpen), label, theme)
                    .on_click(cx.listener(move |this, _, _, cx| match shown {
                        // Everything it had to say is there.
                        true => {
                            this.away(id, cx);
                            cx.emit(JobsEvent::Show(first.clone()));
                        }
                        false => outside::reveal(cx, &first),
                    })),
            );
        }
        if matches!(job.one.state, State::Stopped | State::Failed(_)) {
            let label = if stopped { "Go on" } else { "Try again" };
            buttons.push(
                outline_button(name("video-job-again"), Some(Icon::Refresh), label, theme)
                    .on_click(move |_, _, _| exports::again(id)),
            );
        }
        let buttons = (!buttons.is_empty())
            .then(|| div().flex().gap(px(SPACE_SM)).pt(px(2.)).children(buttons));
        div()
            .id(name("video-job"))
            .occlude()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .pt(px(10.))
            .px(px(14.))
            .pb(px(14.))
            .rounded(px(RADIUS_LG + 2.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.window_border)
            .shadow_lg()
            .text_size(px(TEXT_UI))
            .text_color(theme.text)
            .on_hover(cx.listener(move |this, on: &bool, _, _| {
                if *on {
                    this.over = Some(id);
                } else if this.over == Some(id) {
                    this.over = None;
                    if let Some(at) = this.goes.get_mut(&id) {
                        *at = (*at).max(Instant::now() + LEFT);
                    }
                }
            }))
            .child(head)
            .children(rows)
            .children(text)
            .children(facts)
            .children(buttons)
            .into_any_element()
    }

    /// Every file on a line of its own: its shape, how far it is or how large
    /// it has become.
    fn files(&self, job: &Job, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let now = match &job.one.state {
            State::Working(now) | State::Paused(now) => Some(now),
            _ => None,
        };
        let far = |i: usize| now.map_or(0., |n| n.each.get(i).copied().unwrap_or(n.part));
        // The first one that is not ready says how long all of it still takes.
        let first = (0..job.one.files.len()).find(|i| job.one.files[*i].is_none());
        let row = |(i, file): (usize, &File)| {
            let end = job.one.files.get(i).and_then(Option::as_ref);
            let (ink, said) = match end {
                Some(Ok(done)) => (theme.accent_green, words::weight(done.bytes)),
                Some(Err(_)) => (theme.warn, "Did not work".into()),
                None if job.one.state.over() => (theme.text_faint, "Not finished".into()),
                None if now.is_none() => (theme.text_faint, "Waits".into()),
                None if far(i) == 0. && first != Some(i) => (theme.text_faint, "Next".into()),
                None => {
                    let left = now.and_then(|n| n.left).filter(|_| first == Some(i));
                    let left = left.and_then(|s| Duration::try_from_secs_f32(s).ok());
                    let left = left.map(|l| format!(" \u{b7} {} left", takes(l)));
                    (theme.text_faint, format!("{:.0}%{}", far(i) * 100., left.unwrap_or_default()))
                }
            };
            let done = end.and_then(|e| e.as_ref().ok());
            let buttons = done.map(|d| self.file_buttons((job.one.id, i), d, theme, cx));
            let line = div()
                .h(px(26.))
                .flex()
                .items_center()
                .gap(px(SPACE_MD))
                .child(sign(file, ink, theme))
                .child(div().flex_1().min_w_0().ellipsis().child(named(file, done)))
                .child(div().text_size(px(TEXT_META)).text_color(theme.text_faint).child(said))
                .children(buttons);
            let bar = (end.is_none() && !job.one.state.over()).then(|| {
                let done = theme.accent_green;
                div()
                    .ml(px(SIGN + SPACE_MD))
                    .h(px(3.))
                    .rounded(px(2.))
                    .bg(lifted(theme, 0.1))
                    .child(
                        div().h_full().rounded(px(2.)).bg(done).w(relative(far(i).clamp(0., 1.))),
                    )
            });
            div().flex().flex_col().gap(px(3.)).child(line).children(bar)
        };
        let rows: Vec<Div> = job.one.order.files.iter().enumerate().map(row).collect();
        div()
            .id(SharedString::from(format!("video-job-files-{}", job.one.id)))
            .flex()
            .flex_col()
            .gap(px(5.))
            .max_h(px(236.))
            .overflow_y_scroll()
            .children(rows)
            .into_any_element()
    }

    /// Playing a finished file, and finding it.
    fn file_buttons(
        &self,
        (job, i): (u64, usize),
        done: &Done,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = |key: &str| SharedString::from(format!("{key}-{job}-{i}"));
        let (path, own) = (done.path.clone(), done.path.clone());
        let plays = is_shown(&done.path, || done.bytes) || is_sound(&done.path);
        let play = plays.then(|| {
            icon_button_sm(name("video-made-play"), Icon::PlayFilled, theme)
                .tooltip(tooltip("Play it"))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(JobsEvent::Watch(path.clone()))))
        });
        div().flex().gap(px(2.)).mr(px(-6.)).children(play).child(
            icon_button_sm(name("video-made-folder"), Icon::FolderOpen, theme)
                .tooltip(tooltip("Show in folder"))
                .on_click(move |_, _, cx| outside::reveal(cx, &own)),
        )
    }
}

/// `Your video is ready`, `3 videos are ready`.
fn ready(files: &[File]) -> String {
    let what = match files.first().map(|f| f.format) {
        Some(Format::Gif) => ["GIF", "GIFs"],
        Some(f) if f.is_folder() => return "Your pictures are ready".into(),
        Some(Format::Webp | Format::Apng) => ["picture", "pictures"],
        Some(f) if !f.has_picture() => ["sound", "sounds"],
        _ => ["video", "videos"],
    };
    match files.len() {
        1 => format!("Your {} is ready", what[0]),
        n => format!("{n} {} are ready", what[1]),
    }
}

/// `1080 × 1920`, and which kind of file when it is not the usual one.
fn named(file: &File, done: Option<&Done>) -> String {
    let kind = short(file.format);
    if !file.format.has_picture() {
        return kind.into();
    }
    let size = words::size(done.map_or(file.sized(), |d| d.size));
    if file.format == Format::H264 { size } else { format!("{size} \u{b7} {kind}") }
}

fn sign(file: &File, ink: Rgba, _: &Theme) -> Div {
    let sign = if file.format.has_picture() {
        outline(file.size, 14., ink).into_any_element()
    } else {
        icon(Icon::Music).size(px(15.)).text_color(ink).into_any_element()
    };
    div().flex_none().w(px(SIGN)).flex().items_center().justify_center().child(sign)
}

/// How long it took, how fast that was, and what was there from before.
fn facts(done: &[&Done], took: Option<Duration>, theme: &Theme) -> Div {
    let row = |label: &'static str, value: String| {
        div()
            .h(px(24.))
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_color(theme.text_muted).child(label))
            .child(value)
    };
    let sum = |i: usize| done.iter().map(|d| d.kept[i]).sum::<u32>();
    let ([kept, all], plays) = ([sum(0), sum(1)], done.iter().map(|d| d.seconds).sum::<f64>());
    let took = took.map(|t| t.as_secs_f64());
    let made = took.map(|s| match s {
        s if s < 1. => "less than a second".into(),
        s if s < 10. => format!("{s:.1} s"),
        s => takes(Duration::from_secs_f64(s)),
    });
    let speed = took.map(|s| plays / s.max(0.05)).filter(|_| kept == 0).map(|k| match k {
        k if k >= 9.95 => format!("{k:.0}\u{d7} as fast as it plays"),
        k => format!("{k:.1}\u{d7} as fast as it plays"),
    });
    let again = (kept > 0).then(|| match kept == all {
        true => "All of it, nothing had changed".into(),
        false => format!("{kept} of {all} pieces"),
    });
    div()
        .pt(px(6.))
        .border_t_1()
        .border_color(mix(theme.popover, theme.border, 0.8))
        .children(made.map(|v| row("Made in", v)))
        .children(speed.map(|v| row("Speed", v)))
        .children(again.map(|v| row("Used again", v)))
}

impl Render for Jobs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = active_theme(window, cx);
        let mut jobs = exports::jobs(&self.folder);
        jobs.retain(|job| !self.aside.contains(&job.one.id));
        // From now on somebody can read it.
        if window.is_window_active() {
            for job in jobs.iter().take(MOST).filter(|j| j.one.state.over()) {
                let stays = match job.one.state {
                    State::Done => STAYS[0],
                    State::Stopped => STAYS[1],
                    _ => STAYS[2],
                };
                let end = Instant::now() + Duration::from_secs(stays);
                self.goes.entry(job.one.id).or_insert(end);
            }
            self.count_down(cx);
        }
        let cards: Vec<_> = jobs.iter().take(MOST).map(|j| self.card(j, &theme, cx)).collect();
        let more = jobs.len().saturating_sub(MOST);
        div().flex().flex_col().gap(px(SPACE_MD)).children(cards).when(more > 0, |d| {
            d.child(
                div()
                    .px(px(14.))
                    .text_size(px(TEXT_META))
                    .text_color(theme.text_muted)
                    .child(format!("{more} more after these")),
            )
        })
    }
}

/// The cards in the upper right corner of whatever they lie in, over all that
/// is in it.
pub(crate) fn corner(jobs: AnyView, top: f32) -> Div {
    let cards = div().w(px(WIDE)).max_w_full().child(jobs);
    let place = div().absolute().top(px(top)).left(px(AWAY)).right(px(AWAY));
    div().absolute().inset_0().child(layer(place.flex().justify_end().child(cards)))
}
