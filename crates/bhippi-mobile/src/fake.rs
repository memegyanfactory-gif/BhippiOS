//! The built-in test device: a drawn screen that reacts to touches.
//!
//! It stands in for a real phone while the pane, the input mapping and the
//! agent tools are built and tested, and it is what the smoke screens show,
//! so none of that needs an emulator. Like the real stream it only makes a
//! frame when its screen changed, and it draws at the size it is shown at.
//!
//! The screen: a status bar, a grid of tiles (a tap turns one green, Back
//! undoes the last tap, Home clears them all), a line that grows with typed
//! text, a ring where a finger is down, and a ripple where it lifted.

use crate::{
    Device, DeviceSpec, DeviceState, Frame, Input, Key, Layout, ScreenshotReply, UiNode,
    encode_png, screenshot_now,
};

const COLS: usize = 3;
const ROWS: usize = 4;
/// Frames a ripple lives for.
const RIPPLE_FRAMES: u32 = 12;

// Colours as [b, g, r, a].
const BACKGROUND: [u8; 4] = [26, 20, 18, 255];
const BAR: [u8; 4] = [40, 32, 30, 255];
const TILE: [u8; 4] = [58, 48, 44, 255];
const TILE_ON: [u8; 4] = [90, 200, 40, 255];
const INK: [u8; 4] = [230, 226, 222, 255];

#[derive(Debug, Clone, Copy)]
struct Ripple {
    x: i32,
    y: i32,
    age: u32,
}

pub struct FakeDevice {
    spec: DeviceSpec,
    layout: Layout,
    /// The screen's size as held now.
    size: (u32, u32),
    on: bool,
    view: (u32, u32),
    dirty: bool,
    seq: u64,
    tiles: [bool; COLS * ROWS],
    /// The order tiles were turned on in, for Back.
    history: Vec<usize>,
    typed: usize,
    finger: Option<(i32, i32)>,
    ripples: Vec<Ripple>,
}

impl FakeDevice {
    pub fn new(spec: DeviceSpec) -> Self {
        let size = (spec.width, spec.height);
        Self {
            spec,
            layout: Layout::default(),
            size,
            on: false,
            view: (0, 0),
            dirty: false,
            seq: 0,
            tiles: [false; COLS * ROWS],
            history: Vec::new(),
            typed: 0,
            finger: None,
            ripples: Vec::new(),
        }
    }

    /// Which tiles are on, row by row (for tests and, later, `mobile_ui`).
    pub fn tiles(&self) -> &[bool] {
        &self.tiles
    }

    /// The middle of tile `index`, in device pixels.
    pub fn tile_centre(&self, index: usize) -> (i32, i32) {
        let (x, y, w, h) = self.tile_rect(index);
        (x + w / 2, y + h / 2)
    }

    /// Tile `index` as (x, y, w, h) in device pixels.
    fn tile_rect(&self, index: usize) -> (i32, i32, i32, i32) {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let gap = w.min(h) / 24;
        let top = h / 8;
        let bottom = h - h / 5;
        let tile_w = (w - gap * (COLS as i32 + 1)) / COLS as i32;
        let tile_h = (bottom - top - gap * (ROWS as i32 + 1)) / ROWS as i32;
        let (col, row) = ((index % COLS) as i32, (index / COLS) as i32);
        (gap + col * (tile_w + gap), top + gap + row * (tile_h + gap), tile_w, tile_h)
    }

    fn tile_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..COLS * ROWS).find(|&i| {
            let (tx, ty, tw, th) = self.tile_rect(i);
            x >= tx && y >= ty && x < tx + tw && y < ty + th
        })
    }

    fn draw(&self) -> Frame {
        let (dw, dh) = self.size;
        let (vw, vh) = match self.view {
            (0, _) | (_, 0) => (dw, dh),
            (w, h) => (w.min(dw), h.min(dh)),
        };
        let mut canvas = Canvas { w: vw, h: vh, scale: vw as f32 / dw as f32, bgra: Vec::new() };
        canvas.bgra = BACKGROUND.repeat((vw * vh) as usize);
        let (w, h) = (dw as i32, dh as i32);
        // Sizes that should not stretch when the screen is turned.
        let short = w.min(h);

        // The status bar (the pane draws the camera hole over it).
        canvas.rect(0, 0, w, short / 11, BAR);

        for index in 0..COLS * ROWS {
            let (x, y, tw, th) = self.tile_rect(index);
            canvas.rect(x, y, tw, th, if self.tiles[index] { TILE_ON } else { TILE });
        }

        // Typed text: one short bar per character, wrapping at the width.
        let (unit, line_y) = (w / 40, h - h / 6);
        for i in 0..self.typed.min(60) as i32 {
            let (col, row) = (i % 30, i / 30);
            canvas.rect(unit * 5 + col * unit, line_y + row * unit * 2, unit * 2 / 3, unit, INK);
        }

        // The three buttons at the bottom.
        let nav_y = h - short / 10;
        for (i, half) in [short / 60, short / 40, short / 60].into_iter().enumerate() {
            canvas.disc(w / 4 * (i as i32 + 1), nav_y, half, INK, 140);
        }

        for ripple in &self.ripples {
            let t = ripple.age as f32 / RIPPLE_FRAMES as f32;
            let radius = (short as f32 * (0.03 + 0.09 * t)) as i32;
            canvas.disc(ripple.x, ripple.y, radius, INK, (110. * (1. - t)) as u8);
        }
        if let Some((x, y)) = self.finger {
            canvas.disc(x, y, short / 22, INK, 150);
        }
        Frame { width: vw, height: vh, bgra: canvas.bgra, seq: self.seq }
    }
}

impl Device for FakeDevice {
    fn spec(&self) -> &DeviceSpec {
        &self.spec
    }

    fn state(&self) -> DeviceState {
        if self.on { DeviceState::Running } else { DeviceState::Off }
    }

    fn start(&mut self) {
        if !self.on {
            self.on = true;
            self.dirty = true;
        }
    }

    fn stop(&mut self) {
        self.on = false;
        self.finger = None;
        self.ripples.clear();
    }

    fn input(&mut self, input: Input) {
        if !self.on {
            return;
        }
        match input {
            Input::Down { x, y } | Input::Move { x, y } => self.finger = Some((x, y)),
            Input::Up { x, y } => {
                // A tap counts where the finger lifts, as on a real screen.
                self.finger = None;
                self.ripples.push(Ripple { x, y, age: 0 });
                if let Some(index) = self.tile_at(x, y) {
                    self.tiles[index] = !self.tiles[index];
                    self.history.retain(|&i| i != index);
                    if self.tiles[index] {
                        self.history.push(index);
                    }
                }
            }
            Input::Key(Key::Back) => {
                if let Some(index) = self.history.pop() {
                    self.tiles[index] = false;
                }
            }
            Input::Key(Key::Home) => {
                self.tiles = [false; COLS * ROWS];
                self.history.clear();
                self.typed = 0;
            }
            Input::Key(_) => {}
            Input::Text(text) => self.typed += text.chars().count(),
        }
        self.dirty = true;
    }

    fn layout(&self) -> Layout {
        self.layout
    }

    fn set_layout(&mut self, layout: Layout) {
        if self.layout == layout {
            return;
        }
        let screen = self.spec.screen(layout);
        self.layout = layout;
        self.size = (screen.width, screen.height);
        // The old view size belongs to the old shape.
        self.view = (0, 0);
        self.finger = None;
        self.ripples.clear();
        self.dirty = true;
    }

    fn set_view_size(&mut self, width: u32, height: u32) {
        if self.view != (width, height) {
            self.view = (width, height);
            self.dirty = true;
        }
    }

    fn screenshot(&mut self, max_side: u32) -> ScreenshotReply {
        // Drawn at the size asked for, without disturbing what the pane shows.
        let (w, h) = self.size;
        let scale = (max_side.max(1) as f32 / w.max(h) as f32).min(1.);
        let size = ((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32);
        let shown = std::mem::replace(&mut self.view, size);
        let frame = self.draw();
        self.view = shown;
        screenshot_now(encode_png(&frame))
    }

    fn ui(&mut self) -> Result<Vec<UiNode>, String> {
        Ok((0..COLS * ROWS)
            .map(|index| {
                let (x, y, w, h) = self.tile_rect(index);
                UiNode {
                    class: "Tile".into(),
                    text: format!("Tile {}", index + 1),
                    bounds: (x, y, x + w, y + h),
                    clickable: true,
                    checked: self.tiles[index],
                    enabled: true,
                    ..UiNode::default()
                }
            })
            .collect())
    }

    fn frame(&mut self) -> Option<Frame> {
        if !self.on || !(self.dirty || !self.ripples.is_empty()) {
            return None;
        }
        self.seq += 1;
        let frame = self.draw();
        self.dirty = false;
        // Ripples grow one step per frame; the frame after the last one
        // shows the screen without it.
        let before = self.ripples.len();
        self.ripples.iter_mut().for_each(|r| r.age += 1);
        self.ripples.retain(|r| r.age < RIPPLE_FRAMES);
        if self.ripples.len() != before {
            self.dirty = true;
        }
        Some(frame)
    }
}

/// A picture being drawn. Shapes are given in device pixels and land at
/// the view's scale.
struct Canvas {
    w: u32,
    h: u32,
    scale: f32,
    bgra: Vec<u8>,
}

impl Canvas {
    fn span(&self, from: i32, len: i32, limit: u32) -> (usize, usize) {
        let a = (from as f32 * self.scale).round().clamp(0., limit as f32) as usize;
        let b = ((from + len) as f32 * self.scale).round().clamp(0., limit as f32) as usize;
        (a, b.max(a))
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, colour: [u8; 4]) {
        let (x0, x1) = self.span(x, w, self.w);
        let (y0, y1) = self.span(y, h, self.h);
        if x0 == x1 {
            return;
        }
        let row = colour.repeat(x1 - x0);
        let stride = self.w as usize * 4;
        for line in y0..y1 {
            let at = line * stride + x0 * 4;
            self.bgra[at..at + row.len()].copy_from_slice(&row);
        }
    }

    /// A filled circle, blended over what is there (`alpha` 255 is solid).
    fn disc(&mut self, cx: i32, cy: i32, radius: i32, colour: [u8; 4], alpha: u8) {
        let (x0, x1) = self.span(cx - radius, radius * 2, self.w);
        let (y0, y1) = self.span(cy - radius, radius * 2, self.h);
        let (fx, fy, fr) =
            (cx as f32 * self.scale, cy as f32 * self.scale, radius as f32 * self.scale);
        let stride = self.w as usize * 4;
        let a = alpha as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - fx, y as f32 + 0.5 - fy);
                if dx * dx + dy * dy > fr * fr {
                    continue;
                }
                let at = y * stride + x * 4;
                for c in 0..3 {
                    let under = self.bgra[at + c] as u32;
                    self.bgra[at + c] = ((colour[c] as u32 * a + under * (255 - a)) / 255) as u8;
                }
            }
        }
    }
}
