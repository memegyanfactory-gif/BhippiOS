//! Video wallpaper playback (Windows Media Foundation) and thumbnails for Bhippi OS.
//!
//! * [`VideoPlayer`]: decodes a video on its own thread with Media Foundation (DXVA decode and
//!   GPU scaling through a D3D11 device manager when available), paces frames to the file's
//!   rate capped at `max_fps`, loops seamlessly, and keeps only the newest frame.
//! * [`VideoWallpaper`] / [`StillWallpaper`]: GPUI entities that paint with cover fit.
//! * [`thumbnail`]: picker thumbnails for videos and stills.
//! * [`diagnostics`]: process CPU / memory readings for benchmarks.

pub mod diagnostics;
mod error;
mod fit;
#[cfg(windows)]
mod mf;
mod pacing;
mod player;
mod still;
mod view;

pub use error::MediaError;
pub use fit::{Fit, Rect, cover_decode_size, fit_rect};
pub use player::{DecodeMode, PlaybackStats, PlayerOptions, VideoFrame, VideoInfo, VideoPlayer};
pub use still::{
    IMAGE_EXTENSIONS, VIDEO_EXTENSIONS, decode_image, is_video_path, load_still_bgra,
    rgba_to_bgra_in_place, thumbnail, to_render_image,
};
pub use view::{StillWallpaper, VideoWallpaper, WallpaperEvent, paint_fitted};
