//! Pure geometry: how a frame of one size is placed in bounds of another.

/// How a wallpaper fills its bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// Fill the bounds, keep aspect ratio, crop whatever overflows (the wallpaper default).
    #[default]
    Cover,
    /// Show the whole image, keep aspect ratio, letterbox the rest.
    Contain,
    /// Native pixel size, centred, cropped if larger.
    Center,
}

/// An axis-aligned rectangle in floating point units (logical pixels for GPUI).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where to draw an image of `image_size` so that it relates to `bounds` according to `fit`.
/// The result is centred on `bounds`; with [`Fit::Cover`] it may extend past them (the caller
/// clips), with [`Fit::Contain`] it lies inside them. Degenerate sizes return `bounds`.
pub fn fit_rect(image_size: (u32, u32), bounds: Rect, fit: Fit) -> Rect {
    let (iw, ih) = (image_size.0 as f32, image_size.1 as f32);
    if iw <= 0.0 || ih <= 0.0 || bounds.width <= 0.0 || bounds.height <= 0.0 {
        return bounds;
    }
    let (w, h) = match fit {
        Fit::Cover => {
            let s = (bounds.width / iw).max(bounds.height / ih);
            (iw * s, ih * s)
        }
        Fit::Contain => {
            let s = (bounds.width / iw).min(bounds.height / ih);
            (iw * s, ih * s)
        }
        Fit::Center => (iw, ih),
    };
    Rect {
        x: bounds.x + (bounds.width - w) / 2.0,
        y: bounds.y + (bounds.height - h) / 2.0,
        width: w,
        height: h,
    }
}

/// The size a source of `source` pixels should be decoded/downscaled to so that it still covers
/// `target` pixels with "cover" fit, without ever upscaling past the source. The aspect ratio of
/// the source is kept; dimensions are rounded to even numbers (video processors prefer that)
/// and are at least 2x2.
pub fn cover_decode_size(source: (u32, u32), target: (u32, u32)) -> (u32, u32) {
    let (sw, sh) = (source.0.max(1) as f64, source.1.max(1) as f64);
    let (tw, th) = (target.0.max(1) as f64, target.1.max(1) as f64);
    let scale = (tw / sw).max(th / sh).min(1.0);
    let even = |v: f64| -> u32 {
        let r = v.round() as u32;
        (r + (r & 1)).max(2)
    };
    let w = even(sw * scale).min(source.0.max(2) & !1);
    let h = even(sh * scale).min(source.1.max(2) & !1);
    (w.max(2), h.max(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, width: w, height: h }
    }

    #[test]
    fn cover_same_aspect_fills_exactly() {
        let out = fit_rect((3840, 2160), r(0.0, 0.0, 1600.0, 900.0), Fit::Cover);
        assert_eq!(out, r(0.0, 0.0, 1600.0, 900.0));
    }

    #[test]
    fn cover_wider_image_crops_sides() {
        // 2:1 image into a square: height matches, width overflows equally on both sides.
        let out = fit_rect((200, 100), r(10.0, 10.0, 100.0, 100.0), Fit::Cover);
        assert_eq!(out, r(-40.0, 10.0, 200.0, 100.0));
    }

    #[test]
    fn cover_taller_image_crops_top_bottom() {
        // 3840x2560 still (3:2) into 16:9 bounds.
        let out = fit_rect((3840, 2560), r(0.0, 0.0, 1600.0, 900.0), Fit::Cover);
        assert!((out.width - 1600.0).abs() < 1e-3);
        assert!((out.height - 1066.6666).abs() < 1e-2);
        assert!((out.y + 83.3333).abs() < 1e-2);
        // Aspect ratio preserved.
        assert!((out.width / out.height - 1.5).abs() < 1e-4);
    }

    #[test]
    fn contain_letterboxes() {
        let out = fit_rect((200, 100), r(0.0, 0.0, 100.0, 100.0), Fit::Contain);
        assert_eq!(out, r(0.0, 25.0, 100.0, 50.0));
    }

    #[test]
    fn center_keeps_native_size() {
        let out = fit_rect((50, 20), r(0.0, 0.0, 100.0, 100.0), Fit::Center);
        assert_eq!(out, r(25.0, 40.0, 50.0, 20.0));
    }

    #[test]
    fn degenerate_inputs_return_bounds() {
        let b = r(1.0, 2.0, 3.0, 4.0);
        assert_eq!(fit_rect((0, 10), b, Fit::Cover), b);
        assert_eq!(fit_rect((10, 10), r(0.0, 0.0, 0.0, 5.0), Fit::Cover).width, 0.0);
    }

    #[test]
    fn decode_size_4k_to_1080p() {
        assert_eq!(cover_decode_size((3840, 2160), (1920, 1080)), (1920, 1080));
        assert_eq!(cover_decode_size((3840, 2160), (1600, 900)), (1600, 900));
    }

    #[test]
    fn decode_size_covers_other_aspect() {
        // Ultrawide window: width drives the scale; height overflows (cropped when painted).
        let (w, h) = cover_decode_size((3840, 2160), (2560, 1080));
        assert_eq!(w, 2560);
        assert_eq!(h, 1440);
        // Portrait window: height drives.
        let (w, h) = cover_decode_size((3840, 2160), (900, 1600));
        assert_eq!(h, 1600);
        assert!(w >= 2844 && w % 2 == 0);
    }

    #[test]
    fn decode_size_never_upscales() {
        assert_eq!(cover_decode_size((1280, 720), (3840, 2160)), (1280, 720));
    }

    #[test]
    fn decode_size_even_and_nonzero() {
        let (w, h) = cover_decode_size((3840, 2160), (1001, 1));
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        assert!(w >= 1001 && h >= 2);
        assert_eq!(cover_decode_size((3840, 2160), (0, 0)), (2, 2));
    }
}
