//! Local chat previews. Only the active clip owns a streaming decoder.
use super::ChatView;
use crate::{
    file_cards::resolve_path,
    icons::{Icon, icon},
    kit::tooltip,
    markdown::{Block, RichText},
    theme::{Theme, active_theme},
};
use gpui::{
    App, Asset, Context, Div, ImageCacheError, ImageSource, ObjectFit, RenderImage, SharedString,
    StyledImage as _, Task, WeakEntity, Window, div, img, prelude::*, px, relative,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::transcript::{ToolCall, ToolState};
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
fn percent(output: &str, elapsed: f32) -> String {
    for token in output.split_whitespace().rev().take(12) {
        if let Some(n) = token
            .trim_end_matches([',', '.', ')'])
            .strip_suffix('%')
            .and_then(|v| v.parse::<u8>().ok())
            .filter(|&v| v <= 100)
        {
            return format!("{}%", n.min(99));
        }
    }
    let estimate = (1. + 95. * elapsed / (elapsed + 34.)) as u8;
    format!("≈{estimate}%")
}
fn generating(start: Instant, output: &str) -> Div {
    let dots = gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            use gpui::{Bounds, fill, point, rgba, size};
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            let time = start.elapsed().as_secs_f32();
            let cols = (w / 14.) as usize;
            let rows = (h / 14.) as usize;
            for y in 0..rows {
                for x in 0..cols {
                    let dx = (x as f32 + 0.5 - cols as f32 * 0.5) * 14.;
                    let dy = (y as f32 + 0.5 - rows as f32 * 0.5) * 14.;
                    let wave = (dx.hypot(dy) * 0.047 - time * 2.4).sin();
                    let radius = 1.75 + 0.57 * wave;
                    let center = point(
                        b.origin.x + px(w * 0.5 + dx - radius),
                        b.origin.y + px(h * 0.5 + dy + wave * 2.1 - radius),
                    );
                    let side = px(radius * 2.);
                    let alpha = (90. + wave * 56.) as u32;
                    window.paint_quad(
                        fill(
                            Bounds { origin: center, size: size(side, side) },
                            rgba(0x06080c00 | alpha),
                        )
                        .corner_radii(px(radius)),
                    );
                }
            }
            window.request_animation_frame();
        },
    )
    .size_full();
    let badge = |label: String| {
        div()
            .rounded_full()
            .bg(gpui::rgba(0x111317ee))
            .text_color(gpui::rgb(0xe9eaed))
            .text_xs()
            .px_2()
            .py_1()
            .child(label)
    };
    div()
        .relative()
        .overflow_hidden()
        .w_full()
        .max_w(px(510.))
        .h(px(224.))
        .mt_2()
        .rounded_lg()
        .border_1()
        .border_color(gpui::rgb(0x43474d))
        .bg(gpui::rgb(0x303338))
        .child(dots)
        .child(
            div()
                .absolute()
                .top_2()
                .right_2()
                .child(badge(percent(output, start.elapsed().as_secs_f32()))),
        )
        .child(div().absolute().bottom_2().left_2().child(badge("Generating image".into())))
}
impl ChatView {
    pub(super) fn track_image_job(&mut self, event: &AgentEvent, at: Option<i64>) {
        match event {
            AgentEvent::ToolStart { tool_call_id, kind, title, input }
                if image_tool(*kind, title, input.as_deref()) =>
            {
                let elapsed = at
                    .map_or(0, |at| bhippi_protocol::now_ms().saturating_sub(at).clamp(0, 86400000))
                    as u64;
                let now = Instant::now();
                self.image_jobs.entry(tool_call_id.clone()).or_insert_with(|| {
                    now.checked_sub(Duration::from_millis(elapsed)).unwrap_or(now)
                });
            }
            AgentEvent::ToolEnd { tool_call_id, .. } => {
                self.image_jobs.remove(tool_call_id);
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
        for tool in tools {
            if !image_tool(tool.kind, &tool.title, tool.input.as_deref()) {
                continue;
            }
            match tool.state {
                ToolState::Running => {
                    if let Some(&start) = self.image_jobs.get(&tool.tool_call_id) {
                        cards.push(generating(start, &tool.output));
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
                                "Image generation failed · {}",
                                why.chars().take(140).collect::<String>()
                            )),
                    );
                }
            }
        }
        if cards.is_empty() && gallery.0.is_empty() {
            return None;
        }
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .children(cards)
                .children(self.gallery(ix, gallery, theme, cx)),
        )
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
        let width = if self.transcript_w > 0. {
            (self.transcript_w - 2. * self.side_pad()).clamp(1., super::COLUMN_WIDTH)
        } else {
            super::COLUMN_WIDTH
        };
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
                let (w, base) = dimensions(n, hint, width < 350.);
                let h = if hint == "large" || n == 1 {
                    base
                } else if hint == "small" {
                    (cell_width * 0.7).clamp(96., 150.)
                } else {
                    (cell_width * 0.72).clamp(144., 260.)
                };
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
                    let surface = t.bg_raised;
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
                    let tile = button
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if movie {
                                this.start_video(id.clone(), open.clone(), true, cx)
                            } else {
                                this.open_image(&open, &extra, cx)
                            }
                        }))
                        .when(movie, |tile| {
                            let key = format!("media-{ix}-{i}");
                            tile.child(
                                div()
                                    .absolute()
                                    .bottom_2()
                                    .left_2()
                                    .id(SharedString::from(format!("play-{key}")))
                                    .size(px(34.))
                                    .rounded_full()
                                    .bg(surface)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(t.text)
                                    .hover(move |s| s.text_color(hover))
                                    .tooltip(tooltip("Play inline"))
                                    .child(icon(Icon::Play).size(px(18.)).text_color(t.text))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.start_video(key.clone(), path.clone(), false, cx);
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
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        self.cinema = big;
        self.player = Some(cx.new(|cx| {
            let mut v = Player {
                key,
                path,
                owner,
                frame: None,
                old: vec![],
                pos: 0.,
                length: 0.,
                playing: false,
                muted: false,
                error: None,
                task: None,
            };
            v.start(cx);
            v
        }));
        cx.notify();
    }
    pub(super) fn cinema_view(&self, t: &Theme) -> Option<Div> {
        if !self.cinema {
            return None;
        }
        Some(div().absolute().inset_0().occlude().bg(t.code_bg).p_3().child(self.player.clone()?))
    }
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
fn clock(s: f64) -> String {
    let s = s as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
pub(super) struct Player {
    key: String,
    path: PathBuf,
    owner: WeakEntity<ChatView>,
    frame: Option<Frame>,
    old: Vec<Frame>,
    pos: f64,
    length: f64,
    playing: bool,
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
    fn start(&mut self, cx: &mut Context<Self>) {
        self.pause(cx);
        self.error = None;
        self.playing = true;
        let path = self.path.clone();
        let at = self.pos;
        let muted = self.muted;
        let (tx, rx) = async_channel::bounded(2);
        // A blocked send wakes up when pausing drops the receiver. Both
        // child processes belong to this worker and are reaped together.
        let spawned = std::thread::Builder::new().name("chat-video".into()).spawn(move || {
            let Ok(mut proc) = decoder(&path, at, false) else { return };
            let length = duration(&path);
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
                    v.error = Some("Cannot play · Check file and FFmpeg");
                }
                cx.notify();
            });
        }));
    }
    fn resize(&self, cx: &mut Context<Self>) {
        let _ = self.owner.update(cx, |chat, cx| {
            chat.cinema = !chat.cinema;
            cx.notify();
        });
    }
}
impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.old.drain(..) {
            let _ = window.drop_image(old);
        }
        let t = active_theme(window, cx);
        let big = self.owner.upgrade().is_some_and(|chat| chat.read(cx).cinema);
        let btn = move |id: &'static str, glyph: Icon, tip: &'static str| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .size(px(26.))
                .cursor_pointer()
                .hover(move |s| s.bg(t.bg_hover))
                .tooltip(tooltip(tip))
                .child(icon(glyph).size(px(16.)).text_color(t.text))
        };
        let play = if self.playing {
            btn("play", Icon::Pause, "Pause")
        } else {
            btn("play", Icon::Play, "Play")
        };
        let sound = if self.muted {
            btn("audio", Icon::VolumeDown, "Unmute").bg(t.bg_active)
        } else {
            btn("audio", Icon::VolumeUp, "Mute")
        };
        let resize = if big {
            btn("resize", Icon::Minimize, "Return to chat")
        } else {
            btn("resize", Icon::Maximize, "Enlarge")
        };
        let progress =
            if self.length > 0. { (self.pos / self.length).clamp(0., 1.) as f32 } else { 0. };
        let bounds =
            std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::<gpui::Pixels>::default()));
        let measured = bounds.clone();
        let seek = div()
            .id("timeline")
            .w_full()
            .h(px(10.))
            .relative()
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .w_full()
                    .h(px(3.))
                    .bg(t.border)
                    .child(div().h_full().w(relative(progress)).bg(t.accent)),
            )
            .child(gpui::canvas(move |b, _, _| measured.set(b), |_, _, _, _| {}).size_full())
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
        let picture = div()
            .id("screen")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(gpui::black())
            .text_color(gpui::white())
            .text_xs()
            .on_click(cx.listener(|v, _, _, cx| v.resize(cx)))
            .children(
                self.frame
                    .clone()
                    .map(|frame| img(frame).size_full().object_fit(ObjectFit::Contain)),
            )
            .when(self.frame.is_none() || self.error.is_some(), |d| {
                d.child(self.error.unwrap_or("Loading…"))
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .text_color(t.text)
            .bg(t.bg_raised)
            .child(picture)
            .child(seek)
            .child(
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .px_1()
                    .pb_1()
                    .gap_1()
                    .child(play.on_click(
                        cx.listener(
                            |v, _, _, cx| if v.playing { v.pause(cx) } else { v.start(cx) },
                        ),
                    ))
                    .child(sound.on_click(cx.listener(|v, _, _, cx| {
                        v.muted = !v.muted;
                        if v.playing {
                            v.start(cx)
                        }
                        cx.notify();
                    })))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_xs()
                            .text_color(t.text_muted)
                            .child(format!("{} / {}", clock(self.pos), clock(self.length))),
                    )
                    .child(resize.on_click(cx.listener(|v, _, _, cx| v.resize(cx))))
                    .child(btn("stop", Icon::Close, "Stop and close").on_click(cx.listener(
                        |v, _, _, cx| {
                            v.pause(cx);
                            let _ = v.owner.update(cx, |chat, cx| {
                                chat.cinema = false;
                                chat.player = None;
                                cx.notify();
                            });
                        },
                    ))),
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
        assert_eq!(percent("Rendering 64%", 9.), "64%");
        assert_eq!(percent("", 0.), "≈1%");
        assert!(percent("", 800.).starts_with("≈9"));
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
