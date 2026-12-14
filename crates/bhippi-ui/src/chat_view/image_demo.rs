//! Smoke: a finished turn about a login page that read a mock, took
//! screenshots and made a logo, with the pictures drawn into a demo
//! folder, for the `chat-image-thumbs` and `image-viewer` screenshots. In
//! memory only: nothing is sent or stored.

use std::path::{Path, PathBuf};

use bhippi_protocol::{AgentEvent, ChatStatus, ToolKind};
use gpui::{Context, Window};
use serde_json::json;

use super::ChatView;

/// A demo picture: name, width, height, base colour, accent colour.
type Picture = (&'static str, u32, u32, [u8; 3], [u8; 3]);

const PICTURES: &[Picture] = &[
    ("mock.png", 1440, 900, [24, 28, 36], [59, 228, 122]),
    ("shots/login-before.png", 1280, 800, [242, 242, 245], [90, 110, 240]),
    ("shots/login-mobile.png", 390, 844, [242, 242, 245], [90, 110, 240]),
    ("assets/logo.png", 512, 512, [18, 20, 24], [59, 228, 122]),
    ("shots/login-after.png", 1280, 800, [20, 22, 28], [59, 228, 122]),
    ("shots/after-dark.png", 1280, 800, [12, 12, 14], [240, 180, 60]),
    ("shots/after-tablet.png", 820, 1180, [20, 22, 28], [59, 228, 122]),
    ("shots/after-wide.png", 1920, 800, [20, 22, 28], [120, 160, 255]),
    ("shots/after-error.png", 1280, 800, [20, 22, 28], [240, 90, 90]),
    ("shots/after-focus.png", 1280, 800, [20, 22, 28], [200, 120, 255]),
];

/// A made-up app screenshot: a top bar, a centred card with fields and a
/// button in the accent colour, and soft side panels.
fn picture(w: u32, h: u32, base: [u8; 3], accent: [u8; 3]) -> image::RgbImage {
    let light = base.iter().map(|&c| u32::from(c)).sum::<u32>() > 380;
    let shade = |c: [u8; 3], d: i16| {
        c.map(|v| (i16::from(v) + if light { -d } else { d }).clamp(0, 255) as u8)
    };
    let panel = shade(base, 14);
    let field = shade(base, 26);
    let line = shade(base, 40);
    let mut img = image::RgbImage::from_pixel(w, h, image::Rgb(base));
    let mut rect = |x0: u32, y0: u32, x1: u32, y1: u32, c: [u8; 3]| {
        for y in y0.min(h)..y1.min(h) {
            for x in x0.min(w)..x1.min(w) {
                img.put_pixel(x, y, image::Rgb(c));
            }
        }
    };
    let bar = (h / 16).max(24);
    rect(0, 0, w, bar, panel);
    rect(w / 40, bar / 3, w / 40 + bar, bar - bar / 3, accent);
    if w > h {
        rect(0, bar, w / 6, h, panel);
        for i in 0..6 {
            let y = bar + 24 + i * (bar + 10);
            rect(w / 60, y, w / 6 - w / 60, y + bar / 2, field);
        }
    }
    let (cw, ch) = ((w / 3).max(300).min(w - 20), (h / 2).max(320).min(h - bar - 20));
    let (cx, cy) = ((w - cw) / 2 + if w > h { w / 12 } else { 0 }, bar + (h - bar - ch) / 2);
    rect(cx, cy, cx + cw, cy + ch, panel);
    rect(cx, cy, cx + cw, cy + 2, line);
    let pad = cw / 10;
    rect(cx + pad, cy + ch / 8, cx + cw / 2, cy + ch / 8 + ch / 14, line);
    for i in 0..2 {
        let y = cy + ch / 3 + i * (ch / 5);
        rect(cx + pad, y, cx + cw - pad, y + ch / 9, field);
    }
    let by = cy + ch - ch / 4;
    rect(cx + pad, by, cx + cw - pad, by + ch / 8, accent);
    img
}

impl ChatView {
    /// Draws the demo pictures into `dir` (skipping those already there).
    pub fn write_demo_images(dir: &Path) -> std::io::Result<()> {
        for &(name, w, h, base, accent) in PICTURES {
            let path = dir.join(name);
            if path.is_file() {
                continue;
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            picture(w, h, base, accent)
                .save(&path)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        Ok(())
    }

    /// The image turn in `dir` (see [`Self::write_demo_images`]), with a
    /// pasted image and a file attached in the composer.
    pub fn demo_images(&mut self, dir: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.set_folder(Some(dir.to_path_buf()), cx);
        let now = bhippi_protocol::now_ms();
        let s = 1_000;
        let at = |p: &str| dir.join(p).to_string_lossy().into_owned();
        let tool = |id: &str, kind, title: &str, input: serde_json::Value| AgentEvent::ToolStart {
            tool_call_id: id.into(),
            kind,
            title: title.into(),
            input: Some(input.to_string()),
        };
        let end = |id: &str, output: &str| AgentEvent::ToolEnd {
            tool_call_id: id.into(),
            ok: true,
            output: (!output.is_empty()).then(|| output.to_string()),
        };
        let say = |id: &str, text: &str| AgentEvent::MessageDone {
            message_id: id.into(),
            text: text.into(),
        };
        let t0 = now - 6 * 60 * s;
        if std::env::var_os("BHIPPI_DEMO_GENERATING").is_some() {
            self.load(
                vec![
                    AgentEvent::UserMessage {
                        message_id: "gen-user".into(),
                        text: "Generate a new login screen.".into(),
                        files: vec![],
                    },
                    AgentEvent::Status { status: ChatStatus::Running },
                    tool("mock", ToolKind::Read, "View mock.png", json!({"path":at("mock.png")})),
                    end("mock", ""),
                    tool("generation", ToolKind::Other, "Generate image", json!({})),
                ],
                cx,
            );
            self.scroll_to_bottom(cx);
            return;
        }
        let sample = std::env::var_os("BHIPPI_TEST_CLIP")
            .is_some_and(|clip| std::fs::copy(clip, dir.join("preview.mp4")).is_ok());
        if sample {
            let events = vec![
                AgentEvent::UserMessage {
                    message_id: "media-request".into(),
                    text: "Show the login preview and the finished layout.".into(),
                    files: Vec::new(),
                },
                say(
                    "media-reply",
                    "[Login preview](preview.mp4) · [Wide layout](shots/after-wide.png) · [Open folder](shots/)\n\n![Dark theme](shots/after-dark.png) · [Tablet](shots/after-tablet.png)",
                ),
                AgentEvent::Status { status: ChatStatus::Done },
            ];
            self.load(events, cx);
            // `BHIPPI_DEMO_VIDEO`: "tile" leaves the poster tile, "cinema"
            // opens the big player; otherwise the clip plays in the chat.
            let mode = std::env::var("BHIPPI_DEMO_VIDEO").unwrap_or_default();
            if mode != "tile" {
                let clip = dir.join("preview.mp4");
                self.start_video("media-1-0".into(), clip, mode == "cinema", window, cx);
            }
            self.scroll_to_bottom(cx);
            return;
        }
        let events: Vec<(AgentEvent, i64)> = vec![
            (
                AgentEvent::UserMessage {
                    message_id: "img-u1".into(),
                    text: "Make the login page look like this mock.".into(),
                    files: vec![at("mock.png")],
                },
                t0,
            ),
            (AgentEvent::Status { status: ChatStatus::Running }, t0),
            (
                tool(
                    "img-r1",
                    ToolKind::Read,
                    "Read mock.png",
                    json!({ "file_path": at("mock.png") }),
                ),
                t0 + 2 * s,
            ),
            (end("img-r1", ""), t0 + 3 * s),
            (
                tool(
                    "img-b1",
                    ToolKind::Bash,
                    "npm run shot -- login",
                    json!({ "command": "npm run shot -- login", "description": "Screenshot the login page" }),
                ),
                t0 + 4 * s,
            ),
            (
                end(
                    "img-b1",
                    "> shot login\nSaved shots/login-before.png (1280x800)\nSaved shots/login-mobile.png (390x844)",
                ),
                t0 + 9 * s,
            ),
            (
                tool(
                    "img-w1",
                    ToolKind::Edit,
                    "Write assets/logo.png",
                    json!({ "file_path": "assets/logo.png", "content": "<png>" }),
                ),
                t0 + 12 * s,
            ),
            (end("img-w1", ""), t0 + 13 * s),
            (
                say(
                    "img-a1",
                    "The mock uses a dark card centred on the page with one green button. I made a matching logo and now restyle the page.",
                ),
                t0 + 15 * s,
            ),
            (
                tool(
                    "img-m1",
                    ToolKind::Mcp,
                    "bhippi · screenshot",
                    json!({ "target": "http://localhost:5173/login" }),
                ),
                t0 + 40 * s,
            ),
            (end("img-m1", &format!("[image: {}]", at("shots/login-after.png"))), t0 + 42 * s),
            (
                tool(
                    "img-b2",
                    ToolKind::Bash,
                    "npm run shot -- login --all",
                    json!({ "command": "npm run shot -- login --all", "description": "Screenshot every login state" }),
                ),
                t0 + 44 * s,
            ),
            (
                end(
                    "img-b2",
                    "Saved shots/after-dark.png\nSaved shots/after-tablet.png\nSaved shots/after-wide.png\nSaved shots/after-error.png\nSaved shots/after-focus.png",
                ),
                t0 + 52 * s,
            ),
            (
                say(
                    "img-a2",
                    "Done. The login page now matches the mock in every state; the screenshots are in `shots/`.",
                ),
                t0 + 55 * s,
            ),
            (AgentEvent::Status { status: ChatStatus::Done }, t0 + 56 * s),
        ];
        self.load_timed(events.into_iter().map(|(e, t)| (e, Some(t))).collect(), cx);
        // The turn opened, so its activity lines (and their thumbnails) show.
        let keys: Vec<String> = self.spans.iter().map(super::turn_key).collect();
        self.expanded.extend(keys);
        self.rebuild_rows(0);
        // A pasted image and a file waiting in the composer.
        let pasted: PathBuf = dir.join("pasted-1795982299226-40692-0.png");
        if !pasted.is_file() {
            let _ = picture(900, 600, [30, 30, 40], [240, 180, 60]).save(&pasted);
        }
        let notes = dir.join("notes.txt");
        let _ = std::fs::write(&notes, "Keep the green to the button only.\n");
        self.attachments = vec![pasted, notes];
        cx.notify();
    }
}
