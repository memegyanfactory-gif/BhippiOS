//! Local chat previews. Only the active clip owns a streaming decoder.
use super::ChatView;
use crate::{
    file_cards::resolve_path,
    icons::{Icon, icon},
    kit::{Ellipsis as _, tooltip},
    markdown::{Block, RichText},
    theme::{Theme, active_theme},
};
use gpui::{
    AnyElement, App, Asset, Context, Div, FocusHandle, Hsla, ImageCacheError, ImageSource,
    KeyDownEvent, ObjectFit, RenderImage, SharedString, StyledImage as _, Task, WeakEntity, Window,
    anchored, div, img, point, prelude::*, px, relative,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::transcript::{ToolCall, ToolState, TranscriptItem};
use bhippi_protocol::{AgentEvent, ChatStatus, ToolKind};

fn image_tool(kind: ToolKind, title: &str, input: Option<&str>) -> bool {
    if matches!(kind, ToolKind::Read | ToolKind::Search | ToolKind::Web) {
        return false;
    }
    let lower = title.to_ascii_lowercase();
    if lower.ends_with("__imagegen") || lower.ends_with("__generate_image") {
        return true;
    }
    let name =
        lower.rsplit([':', '.']).next().unwrap_or_default().trim().replace(['-', '_', ' '], "");
    matches!(
        name.as_str(),
        "generateimage"
            | "generateimages"
            | "imagegeneration"
            | "imagegen"
            | "imagegenerate"
            | "generatingimage"
            | "generatingimages"
            | "texttoimage"
            | "createimage"
            | "editimage"
            | "imagegentool"
            | "imagegenerationcall"
            | "mcpimagegenimagegen"
    ) || (matches!(lower.as_str(), "exec" | "functions.exec" | "functions: exec")
        && input.is_some_and(|s| s.contains("tools.image_gen__imagegen(")))
}
/// What a running tool is making, when it is a picture or a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Making {
    Image,
    Video,
}

impl Making {
    fn label(self) -> &'static str {
        match self {
            Self::Image => "Generating image",
            Self::Video => "Generating video",
        }
    }

    /// How long one usually takes when nothing better is known (seconds).
    fn default_seconds(self) -> f32 {
        match self {
            Self::Image => 40.,
            Self::Video => 150.,
        }
    }
}

/// An image or video being made by a tool call.
#[derive(Debug, Clone, Copy)]
pub(super) struct Job {
    start: Instant,
    /// When the tool started, as recorded with its event (ms).
    at: Option<i64>,
    making: Making,
}

/// Whether a tool call makes an image or a video: an agent's own generation
/// tool, or other software driven through a command or its tools (ComfyUI,
/// a Stable Diffusion web UI, a Blender render).
fn making(kind: ToolKind, title: &str, input: Option<&str>) -> Option<Making> {
    if matches!(kind, ToolKind::Read | ToolKind::Search | ToolKind::Web) {
        return None;
    }
    // Putting shots on a timeline makes none.
    if crate::videos::is_tool(title, input) {
        return None;
    }
    if image_tool(kind, title, input) {
        return Some(Making::Image);
    }
    let lower = title.to_ascii_lowercase();
    let name =
        lower.rsplit([':', '.']).next().unwrap_or_default().trim().replace(['-', '_', ' '], "");
    if matches!(
        name.as_str(),
        "generatevideo"
            | "generatevideos"
            | "videogeneration"
            | "videogen"
            | "texttovideo"
            | "imagetovideo"
            | "createvideo"
            | "animateimage"
    ) {
        return Some(Making::Video);
    }
    let text = format!("{lower} {}", input.unwrap_or_default().to_ascii_lowercase());
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let video = has(&[
        "video",
        "animate",
        "i2v",
        "t2v",
        "img2vid",
        "txt2vid",
        "hunyuanvideo",
        "ltxv",
        "wan2",
        ".mp4",
        ".webm",
    ]);
    let either = if video { Making::Video } else { Making::Image };
    // ComfyUI: a workflow queued over its API, its CLI, or a tool of its own.
    if text.contains("comfy")
        && has(&["/prompt", "queue_prompt", "queue prompt", "workflow", "comfy run", "generate"])
    {
        return Some(either);
    }
    // Stable Diffusion web UIs (AUTOMATIC1111, Forge) over their API.
    if has(&["/sdapi/v1/txt2img", "/sdapi/v1/img2img"]) {
        return Some(Making::Image);
    }
    // A Blender render without its window.
    if text.contains("blender") && has(&[" -b ", "--background"]) {
        if has(&["--render-anim", " -a"]) {
            return Some(Making::Video);
        }
        if has(&["--render-frame", " -f "]) {
            return Some(Making::Image);
        }
    }
    None
}

/// Progress the software itself printed, 0..=0.99: the last "64%" or
/// "12/30" (steps, as ComfyUI and tqdm print them) in its output.
fn reported(output: &str) -> Option<f32> {
    for token in output.split_whitespace().rev().take(16) {
        let token = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '%' && c != '/');
        if let Some(n) = token.strip_suffix('%').and_then(|v| v.parse::<f32>().ok())
            && (0. ..=100.).contains(&n)
        {
            return Some((n / 100.).min(0.99));
        }
        if let Some((n, m)) = token.split_once('/')
            && let (Ok(n), Ok(m)) = (n.parse::<u32>(), m.parse::<u32>())
            && m >= 2
            && n <= m
        {
            return Some((n as f32 / m as f32).min(0.99));
        }
    }
    None
}

/// Where a job stands: how much is done, whether the software said so, and
/// the time left when it can be told (seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Reading {
    done: f32,
    exact: bool,
    left: Option<f32>,
}

/// With the software's own progress the time left follows from its pace.
/// Without it the job is measured against how long such jobs usually take
/// (`usual`); once it runs past four fifths of that, the guess is redone
/// from the time taken so far: a quarter more of it, and a bar that creeps
/// on without ever filling.
fn estimate(reported: Option<f32>, elapsed: f32, usual: f32) -> Reading {
    if let Some(done) = reported {
        let left = (done >= 0.04 && elapsed >= 1.).then(|| elapsed * (1. - done) / done);
        return Reading { done, exact: true, left };
    }
    let usual = usual.max(1.);
    let turn = usual * 0.8;
    if elapsed <= turn {
        return Reading {
            done: (elapsed / usual).max(0.01),
            exact: false,
            left: Some(usual - elapsed),
        };
    }
    Reading { done: 0.8 + 0.17 * (1. - turn / elapsed), exact: false, left: Some(elapsed * 0.25) }
}

/// How long the last few jobs of each kind took in this run of the app, so
/// the next guess starts from what this PC and this software really do.
static TOOK: std::sync::Mutex<[Vec<f32>; 2]> = std::sync::Mutex::new([Vec::new(), Vec::new()]);

fn took(making: Making, seconds: f32) {
    if !(2. ..=7200.).contains(&seconds) {
        return;
    }
    let mut all = TOOK.lock().unwrap_or_else(|e| e.into_inner());
    let list = &mut all[making as usize];
    list.push(seconds);
    if list.len() > 9 {
        list.remove(0);
    }
}

/// The usual time of a job: the median of the recent ones, else a default.
fn usual(making: Making) -> f32 {
    let all = TOOK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = all[making as usize].clone();
    if list.is_empty() {
        return making.default_seconds();
    }
    list.sort_by(f32::total_cmp);
    list[list.len() / 2]
}

fn smooth(v: f32) -> f32 {
    let v = v.clamp(0., 1.);
    v * v * (3. - 2. * v)
}

fn mix(a: gpui::Rgba, b: gpui::Rgba, t: f32, alpha: f32) -> gpui::Rgba {
    let t = t.clamp(0., 1.);
    gpui::Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: alpha.clamp(0., 1.),
    }
}

/// The ripple grid at a point (`dx`, `dy` from the card's centre, `reach`
/// the centre-to-corner distance): how lit the dot is (0..=1), and how far
/// out it is (0..=1, for the colour). Rings travel outward; the lit disc
/// grows from the centre with `done` and has reached the corners at 0.95.
fn ripple(dx: f32, dy: f32, reach: f32, time: f32, done: f32) -> (f32, f32) {
    let d = dx.hypot(dy);
    let wave = ((d * 0.09 - time * 3.).sin() * 0.5 + 0.5).powi(3);
    let made = smooth((done * reach * 1.05 - d) / 50. + 0.5);
    ((wave * (0.2 + 0.8 * made) + made * 0.12).min(1.), (d / reach.max(1.)).min(1.))
}

/// The accent's companion for the outer rings: the same colour a little
/// further round the wheel (blue goes to violet), so any theme's accent
/// gets a pair that suits it.
fn second_colour(accent: gpui::Rgba) -> gpui::Rgba {
    let mut hsla = Hsla::from(accent);
    hsla.h = (hsla.h + 0.12).fract();
    hsla.into()
}

/// The card shown while an image is being made (the owner's pick, "Ripple
/// grid", 2026-12-15): the chat's own background, a fine grid of tiny
/// squares, soft rings travelling out from the centre that light what is
/// done, and a thin progress line along the bottom. Fades in; drawn every
/// frame while shown.
/// How many pictures one tool call was asked for (1 when it does not say):
/// the count the usual generation tools take (`n`, `count`, `num_images`,
/// `batch_size`…), at most 8 tiles.
fn asked_count(input: Option<&str>) -> usize {
    let Some(serde_json::Value::Object(map)) =
        input.and_then(|i| serde_json::from_str::<serde_json::Value>(i).ok())
    else {
        return 1;
    };
    [
        "n",
        "count",
        "num_images",
        "number_of_images",
        "numberOfImages",
        "num_outputs",
        "batch_size",
        "samples",
    ]
    .iter()
    .find_map(|key| map.get(*key).and_then(serde_json::Value::as_u64))
    .map_or(1, |n| n.clamp(1, 8) as usize)
}

/// One tile of the generating grid. `place` is its number among `of` tiles
/// (the first carries the timer and the estimate; the others their number),
/// `height` the height the finished picture's tile will have.
fn generating(
    job: Job,
    output: &str,
    theme: &Theme,
    (place, of): (usize, usize),
    height: f32,
) -> Div {
    const PITCH: f32 = 8.;
    let theme = *theme;
    let second = second_colour(theme.accent);
    let start = job.start;
    let elapsed = start.elapsed().as_secs_f32();
    let said = reported(output);
    let usual = usual(job.making);
    let now = estimate(said, elapsed, usual);
    let field = gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            use gpui::{Bounds, fill, point, size};
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            let time = start.elapsed().as_secs_f32();
            let appear = smooth(time / 0.45);
            let done = estimate(said, time, usual).done;
            // Each tile of a set ripples on its own beat.
            let time = time + place as f32 * 0.37;
            let (cx, cy) = (w * 0.5, h * 0.5);
            let reach = cx.hypot(cy);
            let cols = (w / PITCH).ceil() as usize;
            let rows = (h / PITCH).ceil() as usize;
            let edge = w * done;
            for row in 0..rows {
                for col in 0..cols {
                    let x = (col as f32 + 0.5) * PITCH;
                    let y = (row as f32 + 0.5) * PITCH;
                    let (glow, far) = ripple(x - cx, y - cy, reach, time, done);
                    let side = 0.9 + 2.2 * glow;
                    let tint = mix(theme.accent, second, far, 1.);
                    let color =
                        mix(theme.text_faint, tint, glow * 1.5, (0.1 + 0.8 * glow) * appear);
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(
                                b.origin.x + px(x - side * 0.5),
                                b.origin.y + px(y - side * 0.5),
                            ),
                            size: size(px(side), px(side)),
                        },
                        color,
                    ));
                }
            }
            // The progress line: a faint track, the done part in the accent.
            let line = px(2.);
            let at = point(b.origin.x, b.origin.y + b.size.height - line);
            window.paint_quad(fill(
                Bounds { origin: at, size: size(b.size.width, line) },
                mix(theme.border, theme.border, 0., 0.9 * appear),
            ));
            window.paint_quad(fill(
                Bounds { origin: at, size: size(px(edge), line) },
                gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(mix(theme.accent, second, 0., appear), 0.),
                    gpui::linear_color_stop(mix(theme.accent, second, 1., appear), 1.),
                ),
            ));
            window.request_animation_frame();
        },
    )
    .size_full();
    // A dot that breathes beside the label.
    let pulse = gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let beat = (start.elapsed().as_secs_f32() * 3.2).sin() * 0.5 + 0.5;
            let radius = 2.4 + 0.9 * beat;
            let mid = b.center();
            window.paint_quad(
                gpui::fill(
                    gpui::Bounds {
                        origin: point(mid.x - px(radius), mid.y - px(radius)),
                        size: gpui::size(px(radius * 2.), px(radius * 2.)),
                    },
                    mix(theme.accent, theme.accent, 0., 0.55 + 0.45 * beat),
                )
                .corner_radii(px(radius)),
            );
        },
    )
    .size(px(8.));
    let pill = || {
        div()
            .flex()
            .items_center()
            .gap(px(crate::theme::SPACE_SM))
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .text_size(px(crate::theme::TEXT_META))
            .px(px(10.))
            .py(px(3.))
    };
    let about = if now.exact { "" } else { "≈" };
    let percent = format!("{about}{}%", (now.done * 100.) as u32);
    let left = now.left.map(|left| format!("{about}{} left", clock(f64::from(left.max(1.)))));
    let first = place == 0;
    let label = if of > 1 {
        format!("{} · {of}", job.making.label())
    } else {
        format!("{} · {}", job.making.label(), stage(now.done))
    };
    let corner = |d: Div| d.absolute().top(px(10.)).right(px(10.));
    div()
        .relative()
        .overflow_hidden()
        .flex_1()
        .min_w_0()
        .h(px(height))
        .rounded(px(crate::theme::RADIUS_LG))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg)
        .child(field)
        .when(!first, |d| {
            d.child(corner(div()).child(
                pill().child(
                    div().text_color(theme.text_muted).child(format!("{} of {of}", place + 1)),
                ),
            ))
        })
        .when(first, |d| {
            d.child(
                corner(div()).child(
                    pill()
                        .child(div().text_color(theme.text_faint).child(clock(f64::from(elapsed))))
                        .children(left.map(|left| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(crate::theme::SPACE_SM))
                                .child(div().w(px(1.)).h(px(10.)).bg(theme.border))
                                .child(div().text_color(theme.text_muted).child(left))
                        }))
                        .child(div().w(px(1.)).h(px(10.)).bg(theme.border))
                        .child(div().text_color(theme.text).child(percent)),
                ),
            )
            .child(
                div().absolute().bottom(px(12.)).left(px(10.)).child(
                    pill().child(pulse).child(div().text_color(theme.text_muted).child(label)),
                ),
            )
        })
}

/// A gallery tile's height: one picture alone is tall, several share rows.
fn tile_height(n: usize, hint: &str, cell_width: f32, narrow: bool) -> f32 {
    let (_, base) = dimensions(n, hint, narrow);
    if hint == "large" || n == 1 {
        base
    } else if hint == "small" {
        (cell_width * 0.7).clamp(96., 150.)
    } else {
        (cell_width * 0.72).clamp(144., 260.)
    }
}
impl ChatView {
    pub(super) fn track_image_job(&mut self, event: &AgentEvent, at: Option<i64>) {
        match event {
            AgentEvent::ToolStart { tool_call_id, kind, title, input } => {
                let Some(making) = making(*kind, title, input.as_deref()) else { return };
                let elapsed = at
                    .map_or(0, |at| bhippi_protocol::now_ms().saturating_sub(at).clamp(0, 86400000))
                    as u64;
                let now = Instant::now();
                self.image_jobs.entry(tool_call_id.clone()).or_insert_with(|| Job {
                    start: now.checked_sub(Duration::from_millis(elapsed)).unwrap_or(now),
                    at,
                    making,
                });
            }
            AgentEvent::ToolEnd { tool_call_id, ok, .. } => {
                // A finished job teaches the next estimate how long they take.
                if let Some(job) = self.image_jobs.remove(tool_call_id)
                    && *ok
                {
                    let seconds = match (job.at, at) {
                        (Some(from), Some(to)) => (to - from) as f32 / 1000.,
                        _ => job.start.elapsed().as_secs_f32(),
                    };
                    took(job.making, seconds);
                }
            }
            AgentEvent::TurnInterrupted
            | AgentEvent::Error { fatal: true, .. }
            | AgentEvent::Status {
                status: ChatStatus::Idle | ChatStatus::Done | ChatStatus::Error,
            } => self.image_jobs.clear(),
            _ => {}
        }
    }
    pub(super) fn generation_cards(
        &self,
        ix: usize,
        tools: &[&ToolCall],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let mut gallery = Gallery::default();
        let mut cards = Vec::new();
        let mut running = Vec::new();
        for tool in tools {
            for film in self.exported(ix, tool) {
                gallery.add(film, String::new());
            }
            if making(tool.kind, &tool.title, tool.input.as_deref()).is_none() {
                continue;
            }
            match tool.state {
                ToolState::Running => {
                    if let Some(&job) = self.image_jobs.get(&tool.tool_call_id) {
                        running.push((
                            job,
                            tool.output.as_str(),
                            asked_count(tool.input.as_deref()),
                        ));
                    }
                }
                ToolState::Ok => {
                    for path in self.tool_thumb_paths(tool) {
                        gallery.add(path, String::new())
                    }
                }
                ToolState::Failed => {
                    let why = tool
                        .output
                        .lines()
                        .find(|s| !s.trim().is_empty())
                        .unwrap_or("No reason reported by the provider.");
                    cards.push(
                        div()
                            .mt_2()
                            .rounded_lg()
                            .px_3()
                            .py_2()
                            .bg(theme.bg_raised)
                            .text_color(theme.danger)
                            .text_sm()
                            .child(format!(
                                "Generation failed · {}",
                                why.chars().take(140).collect::<String>()
                            )),
                    );
                }
            }
        }
        if cards.is_empty() && gallery.0.is_empty() && running.is_empty() {
            return None;
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .children(cards)
                // Finished pictures first, then what is still being made.
                .children(self.gallery(ix, gallery, theme, cx))
                .children((!running.is_empty()).then(|| self.generating_grid(&running, theme))),
        )
    }
}

impl ChatView {
    /// The films this step exported from a timeline, unless the answer after
    /// it shows them itself.
    fn exported(&self, ix: usize, tool: &ToolCall) -> Vec<PathBuf> {
        let dir = self.folder.as_deref();
        let films = crate::videos::exported(tool);
        if films.is_empty() {
            return Vec::new();
        }
        let mut said = Gallery::default();
        for item in self.transcript.items().iter().skip(ix) {
            match item {
                TranscriptItem::User(_) => break,
                TranscriptItem::Assistant(answer) if answer.done => {
                    if let Some(parsed) = self.markdown.get(&answer.message_id) {
                        said.blocks(parsed.blocks(), dir);
                    }
                }
                _ => {}
            }
        }
        let films = films.iter().map(|film| resolve_path(film, dir));
        films.filter(|film| !said.0.iter().any(|(shown, _)| shown == film)).collect()
    }
}

fn video(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "mp4"
                | "mov"
                | "mkv"
                | "webm"
                | "m4v"
                | "avi"
                | "mpeg"
                | "mpg"
                | "mts"
                | "m2ts"
                | "ts"
                | "3gp"
                | "3g2"
                | "flv"
                | "wmv"
                | "asf"
                | "ogv"
                | "ogg"
                | "vob"
                | "mxf"
                | "divx"
                | "f4v"
                | "m2v"
                | "hevc"
                | "h264"
                | "av1"
                | "rm"
                | "rmvb"
                | "dv"
                | "mjpeg"
                | "y4m"
        )
    })
}
fn local(p: &Path) -> bool {
    let s = p.to_string_lossy();
    !s.starts_with(r"\\") && !s.starts_with("//") && !s.starts_with("/dev/") && !s.contains("://")
}
#[derive(Default)]
pub(super) struct Gallery(Vec<(PathBuf, String)>);
impl Gallery {
    fn add(&mut self, p: PathBuf, hint: String) {
        let p = if local(&p) { bhippi_protocol::existing_or_kept(p) } else { p };
        if local(&p)
            && (video(&p) || bhippi_protocol::is_picture_path(&p))
            && !self.0.iter().any(|(a, _)| a == &p)
        {
            self.0.push((p, hint));
        }
    }
    fn rich(&mut self, text: &RichText, dir: Option<&Path>) {
        for l in &text.links {
            if crate::markdown::render::is_local_link(&l.url) {
                let hint = text
                    .media_titles
                    .iter()
                    .find(|(url, _)| url == &l.url)
                    .map(|(_, t)| t.to_lowercase())
                    .unwrap_or_default();
                self.add(resolve_path(&l.url, dir), hint);
            }
        }
    }
    pub(super) fn blocks<'a>(
        &mut self,
        blocks: impl Iterator<Item = &'a Block>,
        dir: Option<&Path>,
    ) {
        for b in blocks {
            match b {
                Block::Paragraph(t) | Block::Heading { text: t, .. } => self.rich(t, dir),
                Block::List { items, .. } => {
                    for i in items {
                        self.blocks(i.blocks.iter(), dir)
                    }
                }
                Block::Quote(bs) => self.blocks(bs.iter(), dir),
                Block::Table { header, rows, .. } => {
                    for t in header.iter().chain(rows.iter().flatten()) {
                        self.rich(t, dir)
                    }
                }
                _ => {}
            }
        }
    }
}
fn dimensions(n: usize, hint: &str, narrow: bool) -> (f32, f32) {
    match (n, hint, narrow) {
        (_, "small", _) => (0.48, 150.),
        (_, "large", false) => (1., 400.),
        (1, _, false) => (1., 308.),
        (1, _, true) => (1., 216.),
        (_, _, true) => (1., 184.),
        _ => (0.48, 180.),
    }
}
/// Give each row equal-width cells. When only one would remain, move
/// a cell down from the preceding row (seven becomes four plus three).
fn row_sizes(count: usize, width: f32, compact: bool) -> Vec<usize> {
    let gap = crate::theme::SPACE_MD;
    let minimum = if compact { 124. } else { 176. };
    let capacity = (((width + gap) / (minimum + gap)).floor() as usize).clamp(1, 4);
    if count == 0 {
        return vec![];
    }
    let rows = count.div_ceil(capacity);
    let per = count / rows;
    let extra = count % rows;
    (0..rows)
        .map(|i| per + usize::from(if per == 1 { i >= rows - extra } else { i < extra }))
        .collect()
}
fn hint_class(hint: &str) -> &str {
    match hint {
        "large" | "small" => hint,
        _ => "",
    }
}
impl ChatView {
    pub(super) fn sent_media(
        &self,
        ix: usize,
        text: &str,
        files: &[String],
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let mut g = Gallery::default();
        let mut rich = RichText::plain(text);
        rich.detect_links();
        g.rich(&rich, self.folder.as_deref());
        for file in files {
            g.add(resolve_path(file, self.folder.as_deref()), String::new());
        }
        self.gallery(ix, g, theme, cx)
    }
    /// The width pictures in the chat are laid out in.
    fn media_width(&self) -> f32 {
        if self.transcript_w > 0. {
            (self.transcript_w - 2. * self.side_pad()).clamp(1., super::COLUMN_WIDTH)
        } else {
            super::COLUMN_WIDTH
        }
    }

    /// The tiles of what is being made, in the rows and sizes the finished
    /// pictures will take in the gallery, so nothing jumps when they arrive.
    fn generating_grid(&self, jobs: &[(Job, &str, usize)], theme: &Theme) -> Div {
        let gap = crate::theme::SPACE_MD;
        let width = self.media_width();
        let total: usize = jobs.iter().map(|(_, _, count)| count).sum();
        let mut tiles = jobs.iter().flat_map(|(job, output, count)| {
            (0..*count).map(move |place| (job, output, place, *count))
        });
        let mut grid = div().mt_2().flex().flex_col().gap(px(gap)).w_full().min_w_0();
        for columns in row_sizes(total, width, false) {
            let cell_width = (width - gap * (columns - 1) as f32) / columns as f32;
            let height = tile_height(total, "", cell_width, width < 350.);
            let mut row = div().flex().gap(px(gap)).w_full().min_w_0();
            for (job, output, place, count) in tiles.by_ref().take(columns) {
                row = row.child(generating(*job, output, theme, (place, count), height));
            }
            grid = grid.child(row);
        }
        grid
    }

    pub(super) fn gallery(
        &self,
        ix: usize,
        g: Gallery,
        t: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if g.0.is_empty() {
            return None;
        }
        let pics: Vec<_> = g.0.iter().filter(|(p, _)| !video(p)).map(|(p, _)| p.clone()).collect();
        let gap = crate::theme::SPACE_MD;
        let width = self.media_width();
        let mut grid = div().mt_2().relative().flex().flex_col().gap(px(gap)).w_full().min_w_0();
        let n = g.0.len();
        let pics = std::rc::Rc::new(pics);
        let mut cells = g.0.iter().enumerate();
        for group in g.0.chunk_by(|a, b| hint_class(&a.1) == hint_class(&b.1)) {
            let hint = hint_class(&group[0].1);
            let rows = if hint == "large" {
                vec![1; group.len()]
            } else {
                row_sizes(group.len(), width, hint == "small")
            };
            for columns in rows {
                let mut row = div().flex().gap(px(gap)).w_full().min_w_0();
                let cell_width = (width - gap * (columns - 1) as f32) / columns as f32;
                let (w, _) = dimensions(n, hint, width < 350.);
                let h = tile_height(n, hint, cell_width, width < 350.);
                for (i, (path, _)) in cells.by_ref().take(columns) {
                    let path = path.clone();
                    let id = format!("media-{ix}-{i}");
                    let movie = video(&path);
                    let selected = self.player.as_ref().filter(|v| {
                        v.read(cx).key == id && v.read(cx).path == path && !self.cinema
                    });
                    let card = div()
                        .flex_1()
                        .min_w_0()
                        .when(hint == "small" && columns == 1, |d| d.max_w(relative(w)))
                        .h(px(h))
                        .rounded_lg()
                        .overflow_hidden()
                        .bg(t.code_bg)
                        .border_1()
                        .border_color(t.border);
                    if movie && let Some(player) = selected {
                        row = row.child(card.child(player.clone()));
                        continue;
                    }
                    let source = if movie {
                        poster(path.clone())
                    } else {
                        crate::image_load::scaled_source(&path, if n > 1 { 800 } else { 1440 })
                    };
                    let fallback_path = path.clone();
                    let muted = t.text_muted;
                    let hover = t.accent;
                    let button = div()
                        .id(SharedString::from(id.clone()))
                        .size_full()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .tooltip(tooltip(path.to_string_lossy().into_owned()))
                        .child(
                            img(source)
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                                .with_loading(move || {
                                    div().text_color(muted).child("Loading…").into_any_element()
                                })
                                .with_fallback(move || {
                                    div()
                                        .text_color(muted)
                                        .text_xs()
                                        .child(if movie {
                                            "Video preview unavailable"
                                        } else {
                                            crate::image_load::failure_reason(&fallback_path)
                                        })
                                        .into_any_element()
                                }),
                        );
                    let extra = pics.clone();
                    let open = path.clone();
                    let menu = path.to_string_lossy().into_owned();
                    let tile = button
                        // A right click: Open, Show in Folder.
                        .on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.file_menu = Some((menu.clone(), e.position));
                                cx.notify();
                            }),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if movie {
                                this.start_video(id.clone(), open.clone(), true, window, cx)
                            } else {
                                this.open_image(&open, &extra, cx)
                            }
                        }))
                        .when(movie, |tile| {
                            let key = format!("media-{ix}-{i}");
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let knob = if h < 130. { 40. } else { 52. };
                            tile
                                // A soft scrim, so the controls read on any poster.
                                .child(div().absolute().inset_0().bg(gpui::rgba(0x0000_0038)))
                                .child(
                                    div()
                                        .absolute()
                                        .size(px(knob))
                                        .rounded_full()
                                        .bg(gpui::rgba(0x0000_0099))
                                        .border_1()
                                        .border_color(white(0.28))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            icon(Icon::Play)
                                                .size(px(knob * 0.42))
                                                .text_color(white(0.96)),
                                        ),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(8.))
                                        .left(px(8.))
                                        .right(px(44.))
                                        .flex()
                                        .child(
                                            div()
                                                .h(px(24.))
                                                .max_w_full()
                                                .min_w_0()
                                                .px(px(9.))
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .rounded_full()
                                                .bg(gpui::rgba(0x0000_00a6))
                                                .text_xs()
                                                .text_color(white(0.62))
                                                .child("Video")
                                                .child(
                                                    div()
                                                        .min_w_0()
                                                        .ellipsis()
                                                        .text_color(white(0.94))
                                                        .child(name),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(6.))
                                        .right(px(8.))
                                        .id(SharedString::from(format!("play-{key}")))
                                        .size(px(28.))
                                        .rounded_full()
                                        .bg(gpui::rgba(0x0000_00a6))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(gpui::rgba(0x0000_00e0)))
                                        .tooltip(tooltip("Play here in the chat"))
                                        .child(
                                            icon(Icon::Message)
                                                .size(px(15.))
                                                .text_color(white(0.94)),
                                        )
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.start_video(
                                                key.clone(),
                                                path.clone(),
                                                false,
                                                window,
                                                cx,
                                            );
                                        })),
                                )
                        });
                    row = row.child(card.hover(move |s| s.border_color(hover)).child(tile));
                }
                grid = grid.child(row);
            }
        }
        Some(grid)
    }
    pub(super) fn start_video(
        &mut self,
        key: String,
        path: PathBuf,
        big: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        self.cinema = big;
        let player = cx.new(|cx| {
            let mut v = Player {
                key,
                path,
                owner,
                focus: cx.focus_handle(),
                frame: None,
                old: vec![],
                pos: 0.,
                length: 0.,
                playing: false,
                ended: false,
                muted: false,
                error: None,
                task: None,
            };
            v.start(cx);
            v
        });
        if big {
            // The overlay takes the keys (Esc, Space, arrows, M).
            window.focus(&player.read(cx).focus);
        }
        self.player = Some(player);
        cx.notify();
    }
    /// Stops the clip and closes its player; after the overlay, typing goes
    /// back to the composer.
    pub(super) fn close_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.cinema) {
            self.focus_input(window, cx);
        }
        self.player = None;
        cx.notify();
    }
    /// The big player: over the whole window on the image viewer's dimmed
    /// backdrop, a bounded 16:9 card in the middle.
    pub(super) fn cinema_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.cinema {
            return None;
        }
        let player = self.player.clone()?;
        let vp = window.viewport_size();
        let (w, h) = cinema_size(f32::from(vp.width), f32::from(vp.height));
        let root = div()
            .id("chat-video-cinema")
            .w(vp.width)
            .h(vp.height)
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_00d6))
            .on_click(cx.listener(|this, _, window, cx| this.close_video(window, cx)))
            .child(
                div()
                    .id("chat-video-cinema-frame")
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(14.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(white(0.14))
                    .shadow_lg()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(player),
            );
        Some(
            crate::layer(anchored().position(point(px(0.), px(0.))).child(root))
                .with_priority(100)
                .into_any_element(),
        )
    }
}
/// White at `a`, for the player's always-dark chrome.
fn white(a: f32) -> Hsla {
    gpui::hsla(0., 0., 1., a)
}
/// The seek bar and the button row under the picture.
const PLAYER_BAR: f32 = 58.;
/// The big player's card in a window `vw` by `vh`: a 16:9 picture over the
/// controls, never more than 820 px wide or about 56 % of the window.
fn cinema_size(vw: f32, vh: f32) -> (f32, f32) {
    let by_height = (vh * 0.58 - PLAYER_BAR).max(1.) * 16. / 9.;
    let w = (vw * 0.56).min(by_height).clamp(280., 820.).min((vw - 32.).max(120.));
    (w.round(), (w * 9. / 16.).round() + PLAYER_BAR)
}
fn command(program: &str) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-threads",
        "2",
    ]);
    c
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
type Frame = Arc<RenderImage>;
fn decoder(p: &Path, at: f64, still: bool) -> std::io::Result<Process> {
    if !local(p) || !p.is_file() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let mut cmd = command("ffmpeg");
    cmd.args(["-ss", &at.to_string(), "-i"]).arg(p).args([
        "-an",
        "-sn",
        "-dn",
        "-filter_threads",
        "1",
        "-vf",
        "fps=24,scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2",
        "-pix_fmt",
        "bgra",
    ]);
    if still {
        cmd.args(["-frames:v", "1"]);
    }
    cmd.args(["-f", "rawvideo", "pipe:1"]).spawn().map(Process)
}
fn frame(proc: &mut Process) -> Option<Frame> {
    let mut bytes = vec![0; 960 * 540 * 4];
    proc.0.stdout.as_mut()?.read_exact(&mut bytes).ok()?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(
        960, 540, bytes,
    )?)])))
}
enum Poster {}
impl Asset for Poster {
    type Source = PathBuf;
    type Output = Result<Frame, ImageCacheError>;
    #[allow(clippy::manual_async_fn)]
    fn load(p: PathBuf, _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async move {
            static LIMIT: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _guard = LIMIT.lock().unwrap_or_else(|e| e.into_inner());
            decoder(&p, 0., true)
                .ok()
                .and_then(|mut proc| frame(&mut proc))
                .ok_or_else(|| ImageCacheError::Asset("No preview".into()))
        }
    }
}
fn poster(path: PathBuf) -> ImageSource {
    ImageSource::Custom(Arc::new(move |window: &mut Window, cx: &mut App| {
        window.use_asset::<Poster>(&path, cx)
    }))
}
pub(super) fn previewable(raw: &str) -> bool {
    let p = Path::new(raw);
    local(p) && (video(p) || bhippi_protocol::is_picture_path(p))
}
fn duration(p: &Path) -> f64 {
    command("ffprobe")
        .args(["-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(p)
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.)
        .unwrap_or(0.)
}
/// What a job is doing at this point of its progress, in two words.
fn stage(done: f32) -> &'static str {
    match done {
        d if d < 0.12 => "Reading the prompt",
        d if d < 0.4 => "Composing",
        d if d < 0.8 => "Adding detail",
        _ => "Finishing",
    }
}
fn clock(s: f64) -> String {
    let s = s as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
pub(super) struct Player {
    key: String,
    path: PathBuf,
    owner: WeakEntity<ChatView>,
    focus: FocusHandle,
    frame: Option<Frame>,
    old: Vec<Frame>,
    pos: f64,
    /// The clip's length in seconds, probed once (0 until known).
    length: f64,
    playing: bool,
    /// Played to its end: the play button offers a replay.
    ended: bool,
    muted: bool,
    error: Option<&'static str>,
    task: Option<Task<()>>,
}
impl Player {
    fn pause(&mut self, cx: &mut Context<Self>) {
        self.task = None;
        self.playing = false;
        cx.notify();
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.playing { self.pause(cx) } else { self.start(cx) }
    }
    /// Jumps `by` seconds and plays from there.
    fn skip(&mut self, by: f64, cx: &mut Context<Self>) {
        if self.length > 0. {
            self.pos = (self.pos + by).clamp(0., self.length * 0.999);
            self.start(cx);
        }
    }
    fn mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        if self.playing {
            self.start(cx)
        }
        cx.notify();
    }
    fn start(&mut self, cx: &mut Context<Self>) {
        self.pause(cx);
        self.error = None;
        self.ended = false;
        self.playing = true;
        let path = self.path.clone();
        let at = self.pos;
        let muted = self.muted || bhippi_protocol::quiet();
        let known = self.length;
        let (tx, rx) = async_channel::bounded(2);
        // A blocked send wakes up when pausing drops the receiver. Both
        // child processes belong to this worker and are reaped together.
        let spawned = std::thread::Builder::new().name("chat-video".into()).spawn(move || {
            let Ok(mut proc) = decoder(&path, at, false) else { return };
            // Probed once per player: a seek or a resume reuses it.
            let length = if known > 0. { known } else { duration(&path) };
            let mut sound = None;
            let mut first = true;
            while let Some(image) = frame(&mut proc) {
                if tx.is_closed() {
                    break;
                }
                if first && !muted {
                    sound = command("ffplay")
                        .args(["-nodisp", "-autoexit", "-vn", "-ss", &at.to_string(), "-i"])
                        .arg(&path)
                        .spawn()
                        .ok()
                        .map(Process);
                }
                first = false;
                if tx.send_blocking((image, length)).is_err() {
                    break;
                }
            }
            drop(sound);
        });
        if spawned.is_err() {
            self.playing = false;
            self.error = Some("Could not start player");
            return;
        }
        self.task = Some(cx.spawn(async move |this, cx| {
            let mut start = None;
            let mut index = 0u64;
            while let Ok((image, length)) = rx.recv().await {
                let elapsed = start.get_or_insert_with(Instant::now).elapsed();
                let offset = Duration::from_secs_f64(index as f64 / 24.);
                index += 1;
                if elapsed > offset + Duration::from_millis(80) {
                    continue;
                }
                if offset > elapsed {
                    cx.background_executor().timer(offset - elapsed).await;
                }
                if this
                    .update(cx, |v, cx| {
                        if let Some(old) = v.frame.replace(image) {
                            // Only the most recently painted image needs disposal.
                            if v.old.is_empty() {
                                v.old.push(old);
                            }
                        }
                        v.length = length;
                        v.pos = at + offset.as_secs_f64();
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |v, cx| {
                v.playing = false;
                v.pos = 0.;
                if index == 0 {
                    v.error = Some("Can't play this video. Check the file and FFmpeg.");
                } else {
                    v.ended = true;
                }
                cx.notify();
            });
        }));
    }
    fn big(&self, cx: &App) -> bool {
        self.owner.upgrade().is_some_and(|chat| chat.read(cx).cinema)
    }
    /// Between the chat and the overlay; the clip keeps playing.
    fn resize(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.focus.clone();
        let _ = self.owner.update(cx, |chat, cx| {
            chat.cinema = !chat.cinema;
            if chat.cinema {
                window.focus(&focus);
            } else {
                chat.focus_input(window, cx);
            }
            cx.notify();
        });
    }
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pause(cx);
        let _ = self.owner.update(cx, |chat, cx| chat.close_video(window, cx));
    }
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "space" | "k" => self.toggle(cx),
            "left" => self.skip(-5., cx),
            "right" => self.skip(5., cx),
            "m" => self.mute(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}
impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.old.drain(..) {
            let _ = window.drop_image(old);
        }
        let t = active_theme(window, cx);
        let big = self.big(cx);
        let btn = |id: &'static str, glyph: Icon, tip: &'static str| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .size(px(28.))
                .cursor_pointer()
                .hover(|s| s.bg(white(0.12)))
                .tooltip(tooltip(tip))
                .child(icon(glyph).size(px(16.)).text_color(white(0.92)))
        };
        let play = match (self.playing, self.ended) {
            (true, _) => btn("play", Icon::Pause, "Pause (Space)"),
            (false, true) => btn("play", Icon::Rewind, "Play again"),
            (false, false) => btn("play", Icon::Play, "Play (Space)"),
        };
        let sound = if self.muted {
            btn("audio", Icon::VolumeOff, "Unmute (M)").bg(white(0.16))
        } else {
            btn("audio", Icon::VolumeUp, "Mute (M)")
        };
        let resize = if big {
            btn("resize", Icon::Restore, "Return to chat")
        } else {
            btn("resize", Icon::FitScreen, "Enlarge")
        };
        let progress =
            if self.length > 0. { (self.pos / self.length).clamp(0., 1.) as f32 } else { 0. };
        let bounds =
            std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::<gpui::Pixels>::default()));
        let measured = bounds.clone();
        let seek = div()
            .id("timeline")
            .flex_none()
            .w_full()
            .h(px(16.))
            .px(px(12.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(white(0.16))
                    .child(
                        div()
                            .relative()
                            .h_full()
                            .w(relative(progress))
                            .rounded_full()
                            .bg(t.accent)
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-3.))
                                    .right(px(-5.))
                                    .size(px(10.))
                                    .rounded_full()
                                    .bg(gpui::white()),
                            ),
                    )
                    .child(
                        gpui::canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                            .absolute()
                            .inset_0(),
                    ),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, e: &gpui::MouseDownEvent, _, cx| {
                    let b = bounds.get();
                    if v.length > 0. && b.size.width > px(0.) {
                        let fraction =
                            f32::from(e.position.x - b.origin.x) / f32::from(b.size.width);
                        v.pos = f64::from(fraction.clamp(0., 0.999)) * v.length;
                        v.start(cx);
                    }
                }),
            );
        // What sits over the picture: an error, the wait for the first
        // frame, or (paused) a large play button.
        let note = |glyph: Icon, text: &'static str| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .px(px(16.))
                .text_xs()
                .text_color(white(0.72))
                .child(icon(glyph).size(px(22.)).text_color(white(0.72)))
                .child(text)
        };
        let over = if let Some(error) = self.error {
            Some(note(Icon::AlertTriangle, error))
        } else if self.frame.is_none() {
            Some(note(Icon::Loader, "Loading…"))
        } else if !self.playing {
            let knob = if big { 64. } else { 44. };
            let glyph = if self.ended { Icon::Rewind } else { Icon::Play };
            Some(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::rgba(0x0000_0047))
                    .child(
                        div()
                            .size(px(knob))
                            .rounded_full()
                            .bg(gpui::rgba(0x0000_0099))
                            .border_1()
                            .border_color(white(0.28))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(glyph).size(px(knob * 0.42)).text_color(white(0.96))),
                    ),
            )
        } else {
            None
        };
        let picture = div()
            .id("screen")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .cursor_pointer()
            .bg(gpui::black())
            .on_click(cx.listener(|v, _, _, cx| {
                cx.stop_propagation();
                v.toggle(cx);
            }))
            .children(self.frame.clone().map(|frame| {
                img(frame)
                    .size_full()
                    .rounded_t(px(if big { 13. } else { 7. }))
                    .object_fit(ObjectFit::Contain)
            }))
            .children(over);
        let time = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .whitespace_nowrap()
            .text_xs()
            .text_color(white(0.92))
            .child(clock(self.pos))
            .child(div().text_color(white(0.5)).child(format!("/ {}", clock(self.length))));
        let name = big.then(|| {
            let name =
                self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            div().min_w_0().ellipsis().text_xs().text_color(white(0.5)).child(name)
        });
        div()
            .id("video-player")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .size_full()
            .bg(gpui::rgb(0x0e0e10))
            .child(picture)
            .child(div().flex_none().h(px(4.)))
            .child(seek)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(38.))
                    .px(px(8.))
                    .gap(px(4.))
                    .child(play.on_click(cx.listener(|v, _, _, cx| v.toggle(cx))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .pl(px(4.))
                            .child(time)
                            .children(name),
                    )
                    .child(sound.on_click(cx.listener(|v, _, _, cx| v.mute(cx))))
                    .child(btn("folder", Icon::FolderOpen, "Show in folder").on_click(cx.listener(
                        |v, _, _, cx| {
                            let path = v.path.to_string_lossy().into_owned();
                            let _ = v.owner.update(cx, |_, cx| {
                                cx.emit(super::ChatViewEvent::RevealFile(path));
                            });
                        },
                    )))
                    .child(resize.on_click(cx.listener(|v, _, window, cx| v.resize(window, cx))))
                    .child(
                        btn("stop", Icon::Close, "Close (Esc)")
                            .on_click(cx.listener(|v, _, window, cx| v.close(window, cx))),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_groups_links_without_remote_fetches() {
        let mut g = Gallery::default();
        let blocks = crate::markdown::parse(
            "![A](a.png \"large\") [A](a.png) [Clip](b.mkv) [site](https://example.org/test.jpg)",
        );
        g.blocks(blocks.iter(), None);
        assert_eq!(g.0.len(), 2);
        assert_eq!(dimensions(2, &g.0[0].1, false).0, 1.);
        assert!(dimensions(2, "", false).0 < 0.5);
        assert_eq!(dimensions(2, "", true).0, 1.);
    }
    #[test]
    fn generation_tools_and_progress() {
        for name in [
            "Generate image",
            "image_gen: imagegen",
            "generate_image",
            "generate-image",
            "ImageGeneration",
            "image_gen__imagegen",
        ] {
            assert!(image_tool(ToolKind::Mcp, name, None), "{name}");
        }
        assert!(!image_tool(ToolKind::Read, "View imagegen.png", None));
        assert!(!image_tool(ToolKind::Bash, "cat image_gen.py", None));
        assert_eq!(reported("Rendering 64%"), Some(0.64));
        assert_eq!(reported("done 100%"), Some(0.99));
        // ComfyUI and tqdm print steps.
        assert_eq!(reported(" 40%|####      | 12/30 [00:10<00:15,  1.2it/s]"), Some(0.4));
        assert_eq!(reported("step 15/30"), Some(0.5));
        assert_eq!(reported("saved to out/2026/12"), None);
        assert_eq!(reported(""), None);
    }
    #[test]
    fn other_software_counts_as_generating() {
        let bash = |command: &str| making(ToolKind::Bash, "Run command", Some(command));
        assert_eq!(
            bash(
                r#"{"command":"curl -X POST http://127.0.0.1:8188/prompt -d @comfy_workflow.json"}"#
            ),
            Some(Making::Image)
        );
        assert_eq!(
            bash(r#"{"command":"python comfyui_queue.py --workflow wan2_i2v.json"}"#),
            Some(Making::Video)
        );
        assert_eq!(bash(r#"{"command":"pip install comfyui-manager"}"#), None);
        assert_eq!(
            bash(r#"{"command":"curl http://127.0.0.1:7860/sdapi/v1/txt2img -d @p.json"}"#),
            Some(Making::Image)
        );
        assert_eq!(
            bash(r#"{"command":"blender -b scene.blend --render-anim"}"#),
            Some(Making::Video)
        );
        assert_eq!(bash(r#"{"command":"blender -b scene.blend -f 1"}"#), Some(Making::Image));
        assert_eq!(bash(r#"{"command":"cargo test"}"#), None);
        assert_eq!(making(ToolKind::Mcp, "veo: generate_video", None), Some(Making::Video));
        assert_eq!(making(ToolKind::Mcp, "comfyui: run_workflow", None), Some(Making::Image));
        assert_eq!(making(ToolKind::Read, "comfy workflow.json", None), None);
        let cut = r#"{"commands":"clip_add source=\"comfy/workflow-2.mp4\""}"#;
        assert_eq!(making(ToolKind::Mcp, "bhippi: video_run", Some(cut)), None);
        assert_eq!(making(ToolKind::Mcp, "comfy: video_generate", Some(cut)), Some(Making::Video));
    }
    #[test]
    fn a_tool_asked_for_several_pictures_gets_that_many_tiles() {
        assert_eq!(asked_count(Some(r#"{"prompt":"a cat","n":4}"#)), 4);
        assert_eq!(asked_count(Some(r#"{"prompt":"a cat","num_images":2}"#)), 2);
        assert_eq!(asked_count(Some(r#"{"prompt":"a cat","batch_size":40}"#)), 8);
        assert_eq!(asked_count(Some(r#"{"prompt":"n 4"}"#)), 1);
        assert_eq!(asked_count(Some("not json")), 1);
        assert_eq!(asked_count(None), 1);
        // One alone is as tall as one finished picture; several share rows.
        assert_eq!(tile_height(1, "", 760., false), 308.);
        assert_eq!(tile_height(4, "", 184., false), 144.);
        assert_eq!(row_sizes(4, 760., false).iter().sum::<usize>(), 4);
    }
    #[test]
    fn the_time_left_is_estimated_and_redone() {
        // The software's own number: the time left follows from its pace.
        let said = estimate(Some(0.25), 10., 40.);
        assert_eq!(said, Reading { done: 0.25, exact: true, left: Some(30.) });
        assert_eq!(estimate(Some(0.01), 10., 40.).left, None);
        // No number: measured against the usual time.
        let early = estimate(None, 10., 40.);
        assert_eq!(early, Reading { done: 0.25, exact: false, left: Some(30.) });
        // Past four fifths of it: guessed again from the time taken.
        let late = estimate(None, 80., 40.);
        assert!(!late.exact && late.left == Some(20.));
        assert!((0.8..0.97).contains(&late.done), "{late:?}");
        // The bar never goes back and never fills.
        let mut last = 0.;
        for second in 0..2000 {
            let done = estimate(None, second as f32, 40.).done;
            assert!(done >= last && done < 0.97, "{second}: {done}");
            last = done;
        }
    }
    #[test]
    fn finished_jobs_set_the_usual_time() {
        // Video is not used by any other test in this binary.
        assert_eq!(usual(Making::Video), 150.);
        for seconds in [90., 100., 400.] {
            took(Making::Video, seconds);
        }
        took(Making::Video, 0.2); // too short to be a real job
        assert_eq!(usual(Making::Video), 100.);
    }
    #[test]
    fn the_ripple_lights_from_the_centre_out() {
        let reach = 300.;
        for step in 0..500 {
            let (dx, dy) = (step as f32 * 3.7 % 250., step as f32 * 1.9 % 150.);
            let (glow, far) = ripple(dx, dy, reach, step as f32 * 0.07, step as f32 / 500.);
            assert!((0. ..=1.).contains(&glow) && (0. ..=1.).contains(&far), "{glow} {far}");
        }
        // Early on only the centre is lit; near the end the corners are too.
        let lit = |d: f32, done: f32| {
            (0..40).map(|i| ripple(d, 0., reach, i as f32 * 0.1, done).0).sum::<f32>()
        };
        assert!(lit(10., 0.2) > lit(280., 0.2) * 2.);
        assert!(lit(280., 0.97) > lit(280., 0.2) * 2.);
        assert_eq!(stage(0.05), "Reading the prompt");
        assert_eq!(stage(0.5), "Adding detail");
        assert_eq!(stage(0.95), "Finishing");
        // The second colour is the accent moved round the wheel, same alpha.
        let accent = gpui::rgb(0x3b82f6);
        let second = second_colour(accent);
        assert!(second != accent && second.a == accent.a);
    }
    #[test]
    fn the_big_player_stays_bounded_and_inside_the_window() {
        // A large window: capped at 880 wide, 16:9 over the controls.
        assert_eq!(cinema_size(1920., 1080.), (820., 461. + PLAYER_BAR));
        // An ordinary one: about 62 % of the width.
        let (w, h) = cinema_size(1360., 860.);
        assert!((700. ..=780.).contains(&w) && h < 860. * 0.6, "{w} {h}");
        // Wide and short: the height decides.
        let (w, h) = cinema_size(1600., 500.);
        assert!(h <= 500. * 0.58 + 1. && w < 500., "{w} {h}");
        // Tiny: never wider than the window.
        for (vw, vh) in [(300., 700.), (200., 200.), (640., 360.)] {
            let (w, _) = cinema_size(vw, vh);
            assert!(w <= vw - 32. || w <= 120., "{vw} {vh} {w}");
        }
    }
    #[test]
    fn responsive_rows_balance_and_fit() {
        assert_eq!(row_sizes(1, 760., false), [1]);
        assert_eq!(row_sizes(3, 600., false), [3]);
        assert_eq!(row_sizes(4, 600., false), [2, 2]);
        assert_eq!(row_sizes(5, 760., false), [3, 2]);
        assert_eq!(row_sizes(7, 760., false), [4, 3]);
        assert_eq!(row_sizes(3, 440., false), [1, 2]);
        assert_eq!(row_sizes(3, 300., false), [1, 1, 1]);
        assert_eq!(row_sizes(3, 440., true), [3]);
        for n in 1..50 {
            for width in (240..=760).step_by(8) {
                let rows = row_sizes(n, width as f32, false);
                assert_eq!(rows.iter().sum::<usize>(), n);
                assert!(rows.iter().all(|&c| c > 0 && c <= 4 && c * 176 + (c - 1) * 8 <= width));
            }
        }
    }
    #[test]
    fn local_clip_decodes() {
        let Some(path) = std::env::var_os("BHIPPI_TEST_CLIP") else { return };
        let p = Path::new(&path);
        assert!(duration(p) > 0.);
        let mut proc = decoder(p, 0., false).unwrap();
        assert!(frame(&mut proc).is_some());
        assert!(frame(&mut proc).is_some());
    }
}
