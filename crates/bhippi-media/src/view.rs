//! GPUI integration: `VideoWallpaper` and `StillWallpaper` entities that paint with cover fit.
//!
//! Each frame becomes its own `RenderImage` (GPUI uploads it to the sprite atlas the first
//! time it is painted). The previous frame's image is removed from the atlas with
//! `Window::drop_image` right after the new one is painted, so at most two video textures
//! exist at any time and GPU memory stays flat.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, AppContext, Bounds, ContentMask, Context, Corners, EventEmitter, IntoElement,
    ParentElement, Pixels, Render, RenderImage, Styled, Window, canvas, div, point, px, size,
};
use image::RgbaImage;

use crate::fit::{Fit, Rect, fit_rect};
use crate::player::{PlayerOptions, VideoFrame, VideoPlayer};
use crate::still::load_still_bgra;

/// Emitted by [`VideoWallpaper`] when the video cannot be played (open failed, or the decoder
/// died). The wallpaper switches to its fallback still if it has one.
#[derive(Clone, Debug)]
pub enum WallpaperEvent {
    VideoFailed(String),
}

/// GPU-side state shared between the entity and its paint callback.
#[derive(Default)]
struct PaintState {
    current: Option<Arc<RenderImage>>,
    /// Images replaced since the last paint; removed from the atlas after the next paint.
    retired: Vec<Arc<RenderImage>>,
    requested_target: Option<(u32, u32)>,
}

impl PaintState {
    fn set_image(&mut self, image: Arc<RenderImage>) {
        if let Some(old) = self.current.replace(image) {
            self.retired.push(old);
        }
    }

    /// Paint `current` into `bounds`, then free every retired texture.
    fn paint(&mut self, bounds: Bounds<Pixels>, fit: Fit, window: &mut Window) {
        if let Some(image) = self.current.clone() {
            paint_fitted(window, bounds, image, fit);
        }
        for old in self.retired.drain(..) {
            let _ = window.drop_image(old);
        }
    }

    fn release(&mut self, cx: &mut App) {
        for image in self.current.take().into_iter().chain(self.retired.drain(..)) {
            cx.drop_image(image, None);
        }
    }
}

/// Paint `image` into `bounds` with `fit`, clipped to `bounds`.
pub fn paint_fitted(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    image: Arc<RenderImage>,
    fit: Fit,
) {
    let s = image.size(0);
    let image_size = (s.width.0.max(0) as u32, s.height.0.max(0) as u32);
    // Image pixels are device pixels; convert to logical for Fit::Center.
    let scale = window.scale_factor().max(0.01);
    let logical = match fit {
        Fit::Center => ((image_size.0 as f32 / scale) as u32, (image_size.1 as f32 / scale) as u32),
        _ => image_size,
    };
    let r = fit_rect(
        logical,
        Rect {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        },
        fit,
    );
    let dest = Bounds::new(point(px(r.x), px(r.y)), size(px(r.width), px(r.height)));
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let _ = window.paint_image(dest, Corners::default(), image, 0, false);
    });
}

fn bgra_to_render_image(width: u32, height: u32, data: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buffer = RgbaImage::from_raw(width, height, data)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

fn frame_to_render_image(frame: VideoFrame) -> Option<Arc<RenderImage>> {
    bgra_to_render_image(frame.width, frame.height, frame.data)
}

/// A looping, muted video painted behind everything with cover fit.
///
/// Create with `cx.new(|cx| VideoWallpaper::new(path, PlayerOptions::default(), cx))`.
/// The file is opened on a background thread; until the first frame arrives nothing is painted
/// (put a colour behind it). Call [`set_visible`](Self::set_visible)`(false)` when it is covered,
/// minimized or on battery: decoding stops completely.
pub struct VideoWallpaper {
    path: PathBuf,
    player: Option<Arc<VideoPlayer>>,
    paint: Rc<RefCell<PaintState>>,
    error: Option<String>,
    fallback_path: Option<PathBuf>,
    fallback: Option<gpui::Entity<StillWallpaper>>,
    visible: bool,
    fit: Fit,
}

impl EventEmitter<WallpaperEvent> for VideoWallpaper {}

impl VideoWallpaper {
    pub fn new(path: impl Into<PathBuf>, options: PlayerOptions, cx: &mut Context<Self>) -> Self {
        let path = path.into();
        let open_path = path.clone();
        // Decode size is corrected on first paint from the real bounds.
        let open = cx
            .background_executor()
            .spawn(async move { VideoPlayer::open_with(&open_path, (1920, 1080), options) });
        cx.spawn(async move |this, cx| {
            let result = open.await;
            let _ = this.update(cx, |this, cx| this.on_opened(result, cx));
        })
        .detach();

        let paint = Rc::new(RefCell::new(PaintState::default()));
        let release_paint = paint.clone();
        cx.on_release(move |_, cx| release_paint.borrow_mut().release(cx)).detach();

        Self {
            path,
            player: None,
            paint,
            error: None,
            fallback_path: None,
            fallback: None,
            visible: true,
            fit: Fit::Cover,
        }
    }

    /// Show this still (decoded once, cover fit) if the video cannot be played.
    pub fn with_fallback(mut self, still: impl Into<PathBuf>) -> Self {
        self.fallback_path = Some(still.into());
        self
    }

    /// Change how the frame fills the bounds (default [`Fit::Cover`]).
    pub fn set_fit(&mut self, fit: Fit, cx: &mut Context<Self>) {
        self.fit = fit;
        cx.notify();
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The player, once the file is open (for stats, info, pause state).
    pub fn player(&self) -> Option<&Arc<VideoPlayer>> {
        self.player.as_ref()
    }

    /// Why the video is not playing, if it failed.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Pause decoding while hidden (covered, minimized, on battery); resume when shown again.
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        if let Some(player) = &self.player {
            if visible {
                player.resume();
            } else {
                player.pause();
            }
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    fn on_opened(
        &mut self,
        result: Result<VideoPlayer, crate::MediaError>,
        cx: &mut Context<Self>,
    ) {
        let player = match result {
            Ok(player) => Arc::new(player),
            Err(err) => {
                self.fail(err.to_string(), cx);
                return;
            }
        };
        if !self.visible {
            player.pause();
        }
        // One pending wake-up at most: a slow UI never builds a queue.
        let (tx, rx) = async_channel::bounded::<()>(1);
        player.set_frame_callback(move || {
            let _ = tx.try_send(());
        });
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_ok() {
                let alive = this.update(cx, |this, cx| this.on_frame_signal(cx));
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        self.player = Some(player);
        cx.notify();
    }

    fn on_frame_signal(&mut self, cx: &mut Context<Self>) {
        if let Some(err) = self.player.as_ref().and_then(|p| p.take_error()) {
            self.player = None;
            self.fail(err.to_string(), cx);
            return;
        }
        cx.notify();
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.error = Some(message.clone());
        if let Some(still) = self.fallback_path.clone() {
            self.fallback = Some(cx.new(|cx| StillWallpaper::new(still, cx)));
        }
        cx.emit(WallpaperEvent::VideoFailed(message));
        cx.notify();
    }
}

impl Render for VideoWallpaper {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(fallback) = &self.fallback {
            return div().size_full().child(fallback.clone());
        }
        let state = self.paint.clone();
        let player = self.player.clone();
        let fit = self.fit;
        div().size_full().child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _cx| {
                    let mut st = state.borrow_mut();
                    if let Some(player) = &player {
                        if let Some(image) =
                            player.take_latest_frame().and_then(frame_to_render_image)
                        {
                            st.set_image(image);
                        }
                        let target = device_size(bounds, window.scale_factor());
                        if target.0 > 0 && target.1 > 0 && st.requested_target != Some(target) {
                            st.requested_target = Some(target);
                            player.set_target_size(target);
                        }
                    }
                    st.paint(bounds, fit, window);
                },
            )
            .size_full(),
        )
    }
}

fn device_size(bounds: Bounds<Pixels>, scale: f32) -> (u32, u32) {
    (
        (f32::from(bounds.size.width) * scale).round().max(0.0) as u32,
        (f32::from(bounds.size.height) * scale).round().max(0.0) as u32,
    )
}

/// A single image wallpaper with the same fit rules. Decoded and downscaled once on a
/// background thread to the window's device size (re-decoded only if the window grows past it).
pub struct StillWallpaper {
    path: PathBuf,
    paint: Rc<RefCell<PaintState>>,
    /// Target the current/in-flight decode was made for.
    decoded_for: Option<(u32, u32)>,
    error: Option<String>,
    fit: Fit,
}

impl StillWallpaper {
    pub fn new(path: impl Into<PathBuf>, cx: &mut Context<Self>) -> Self {
        let paint = Rc::new(RefCell::new(PaintState::default()));
        let release_paint = paint.clone();
        cx.on_release(move |_, cx| release_paint.borrow_mut().release(cx)).detach();
        Self { path: path.into(), paint, decoded_for: None, error: None, fit: Fit::Cover }
    }

    pub fn set_fit(&mut self, fit: Fit, cx: &mut Context<Self>) {
        self.fit = fit;
        cx.notify();
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn ensure_decoded(&mut self, target: (u32, u32), cx: &mut Context<Self>) {
        let needs = match self.decoded_for {
            None => true,
            // Only grow: shrinking still looks right (GPU downsamples) and avoids churn.
            Some((w, h)) => target.0 as f32 > w as f32 * 1.1 || target.1 as f32 > h as f32 * 1.1,
        };
        if !needs || target.0 == 0 || target.1 == 0 {
            return;
        }
        self.decoded_for = Some(target);
        let path = self.path.clone();
        let task = cx.background_executor().spawn(async move { load_still_bgra(&path, target) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(img) => {
                        let (w, h) = img.dimensions();
                        if let Some(image) = bgra_to_render_image(w, h, img.into_raw()) {
                            this.paint.borrow_mut().set_image(image);
                        }
                    }
                    Err(err) => this.error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for StillWallpaper {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        self.ensure_decoded(device_size(Bounds::new(point(px(0.), px(0.)), viewport), scale), cx);
        let state = self.paint.clone();
        let fit = self.fit;
        div().size_full().child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| state.borrow_mut().paint(bounds, fit, window),
            )
            .size_full(),
        )
    }
}
