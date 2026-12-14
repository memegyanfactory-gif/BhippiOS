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
    anchored, deferred, div, img, point, prelude::*, px, relative,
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
            deferred(anchored().position(point(px(0.), px(0.))).child(root))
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
        let muted = self.muted;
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
        assert_eq!(percent("Rendering 64%", 9.), "64%");
        assert_eq!(percent("", 0.), "≈1%");
        assert!(percent("", 800.).starts_with("≈9"));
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
