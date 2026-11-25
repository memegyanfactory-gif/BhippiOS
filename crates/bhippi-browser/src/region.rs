//! The shape a tab's native window is clipped to, so the page follows the
//! window's rounded bottom corners instead of squaring them off. Pure
//! geometry; the engine turns it into a Win32 region.

/// A rectangle as Win32 region calls take it: left, top, right, bottom
/// (right and bottom exclusive), in the window's own pixels.
pub type Ltrb = (i32, i32, i32, i32);

/// One piece of the clip; the clip is the union of its pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Rect(Ltrb),
    /// An ellipse in its bounding box, as `CreateEllipticRgn` takes it.
    Ellipse(Ltrb),
}

/// The pieces whose union is a `width`×`height` window with its bottom-left
/// and bottom-right corners rounded by the given radii (physical pixels).
/// `None` when both radii are zero, so the window needs no clip.
pub fn bottom_corners_clip(
    width: i32,
    height: i32,
    left_radius: i32,
    right_radius: i32,
) -> Option<Vec<Piece>> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let half = width / 2;
    let rl = left_radius.clamp(0, height).min(half);
    let rr = right_radius.clamp(0, height).min(width - rl);
    if rl == 0 && rr == 0 {
        return None;
    }
    let mut pieces = vec![
        // The full-height middle, between the corners.
        Piece::Rect((rl, 0, width - rr, height)),
        // Above each corner.
        Piece::Rect((0, 0, rl, height - rl)),
        Piece::Rect((width - rr, 0, width, height - rr)),
    ];
    // CreateEllipticRgn leaves out its right and bottom edges; one extra
    // pixel keeps each curve touching the window's last row and column.
    if rl > 0 {
        pieces.push(Piece::Ellipse((0, height - 2 * rl, 2 * rl + 1, height + 1)));
    }
    if rr > 0 {
        pieces.push(Piece::Ellipse((width - 2 * rr, height - 2 * rr, width + 1, height + 1)));
    }
    pieces.retain(|p| match p {
        Piece::Rect((l, t, r, b)) => r > l && b > t,
        Piece::Ellipse(_) => true,
    });
    Some(pieces)
}

/// Whether pixel (`x`, `y`) (its centre at +0.5) is inside the union, for
/// tests and hit checks.
pub fn clip_contains(pieces: &[Piece], x: i32, y: i32) -> bool {
    pieces.iter().any(|piece| match *piece {
        Piece::Rect((l, t, r, b)) => x >= l && x < r && y >= t && y < b,
        Piece::Ellipse((l, t, r, b)) => {
            let (rx, ry) = ((r - l) as f64 / 2., (b - t) as f64 / 2.);
            let (cx, cy) = (l as f64 + rx, t as f64 + ry);
            let (dx, dy) = ((x as f64 + 0.5 - cx) / rx, (y as f64 + 0.5 - cy) / ry);
            dx * dx + dy * dy <= 1.
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_needs_no_clip() {
        assert_eq!(bottom_corners_clip(800, 600, 0, 0), None);
        assert_eq!(bottom_corners_clip(0, 600, 8, 8), None);
    }

    #[test]
    fn bottom_right_pieces() {
        let pieces = bottom_corners_clip(800, 600, 0, 8).unwrap();
        assert_eq!(
            pieces,
            [
                Piece::Rect((0, 0, 792, 600)),
                Piece::Rect((792, 0, 800, 592)),
                Piece::Ellipse((784, 584, 801, 601)),
            ]
        );
        // Far from the corner: kept, the bottom-left corner too.
        for (x, y) in [(0, 0), (799, 0), (0, 599), (790, 599), (799, 590), (795, 595)] {
            assert!(clip_contains(&pieces, x, y), "({x}, {y})");
        }
        // The corner pixels outside the curve are cut; outside the window is never in.
        for (x, y) in [(799, 599), (799, 598), (798, 599), (800, 10)] {
            assert!(!clip_contains(&pieces, x, y), "({x}, {y})");
        }
    }

    #[test]
    fn both_bottom_corners() {
        let pieces = bottom_corners_clip(400, 300, 10, 10).unwrap();
        assert!(!clip_contains(&pieces, 0, 299) && !clip_contains(&pieces, 399, 299));
        assert!(clip_contains(&pieces, 0, 0) && clip_contains(&pieces, 399, 0));
        assert!(clip_contains(&pieces, 200, 299) && clip_contains(&pieces, 5, 295));
        // A radius bigger than the window is cut down to fit.
        let tiny = bottom_corners_clip(6, 4, 8, 8).unwrap();
        assert!(clip_contains(&tiny, 3, 0));
    }
}
