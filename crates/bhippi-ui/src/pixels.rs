//! Pictures made of small squares: the quality pass's button and an empty
//! project's bubble. Every square lies on whole pixels of the display, so
//! it is sharp at any scale.

use gpui::{Bounds, Hsla, IntoElement, Pixels, Point, canvas, fill, point, prelude::*, px, size};

/// A grid of squares: where it begins, how large they are and the step from
/// one to the next, all in the display's own pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    left: f32,
    top: f32,
    side: f32,
    step: f32,
    scale: f32,
}

impl Grid {
    /// Squares of `side` px with `gap` px between them on a display with
    /// this `scale`. A gap stays one at every scale.
    pub fn new(side: f32, gap: f32, scale: f32) -> Self {
        let side = (side * scale).round().max(1.);
        let gap = if gap > 0. { (gap * scale).round().max(1.) } else { 0. };
        Self { left: 0., top: 0., side, step: side + gap, scale }
    }

    /// The same grid from `origin` on.
    pub fn at(self, origin: Point<Pixels>) -> Self {
        let whole = |v: Pixels| (f32::from(v) * self.scale).round();
        Self { left: whole(origin.x), top: whole(origin.y), ..self }
    }

    /// The same grid with the middle of one of its squares at `middle`, as
    /// near as whole pixels allow.
    pub fn around(self, (col, row): (i32, i32), middle: Point<Pixels>) -> Self {
        let first = |v: Pixels, n: i32| {
            (f32::from(v) * self.scale - self.side / 2. - n as f32 * self.step).round()
        };
        Self { left: first(middle.x, col), top: first(middle.y, row), ..self }
    }

    /// How long `count` squares in a row are, in px.
    pub fn span(&self, count: i32) -> f32 {
        (count as f32 * self.step - (self.step - self.side)) / self.scale
    }

    /// How many squares fit into `length` px.
    pub fn fit(&self, length: f32) -> i32 {
        ((length * self.scale + self.step - self.side) / self.step + 1e-3).floor().max(0.) as i32
    }

    pub fn square(&self, col: i32, row: i32) -> Bounds<Pixels> {
        let to = |start: f32, n: i32| px((start + n as f32 * self.step) / self.scale);
        let side = px(self.side / self.scale);
        Bounds::new(point(to(self.left, col), to(self.top, row)), size(side, side))
    }
}

/// A still picture: a letter for every square of `side` px, coloured by
/// `ink` (`None`: left empty). `gap` px between the squares.
pub fn picture(
    rows: &'static [&'static str],
    side: f32,
    gap: f32,
    ink: impl Fn(u8) -> Option<Hsla> + 'static,
) -> impl IntoElement {
    let (cols, high) = (rows.iter().map(|r| r.len()).max().unwrap_or(0) as i32, rows.len() as i32);
    let rest = Grid::new(side, gap, 1.);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // Rounded to whole pixels it may be a little larger or smaller
            // than its place: it stays in the middle.
            let grid = Grid::new(side, gap, window.scale_factor());
            let inset = |place: Pixels, count: i32| (place - px(grid.span(count))) / 2.;
            let grid = grid.at(bounds.origin
                + point(inset(bounds.size.width, cols), inset(bounds.size.height, high)));
            for (row, letters) in rows.iter().enumerate() {
                for (col, letter) in letters.bytes().enumerate() {
                    if let Some(color) = ink(letter) {
                        window.paint_quad(fill(grid.square(col as i32, row as i32), color));
                    }
                }
            }
        },
    )
    .flex_none()
    .w(px(rest.span(cols)))
    .h(px(rest.span(high)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_are_sharp_at_every_scale() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25, 3.] {
            for (side, gap) in [(2., 1.), (3., 0.), (3., 1.)] {
                let grid = Grid::new(side, gap, scale).at(point(px(10.3), px(7.7)));
                for n in 0..12 {
                    let square = grid.square(n, n + 1);
                    for edge in [square.left(), square.right(), square.top(), square.bottom()] {
                        let at = f32::from(edge) * scale;
                        assert!((at - at.round()).abs() < 1e-2, "{scale}: {at}");
                    }
                    let next = grid.square(n + 1, n + 1).left() - square.right();
                    let between = f32::from(next) * scale;
                    assert!(if gap > 0. { between > 0.99 } else { between.abs() < 1e-2 });
                }
            }
        }
    }

    #[test]
    fn as_many_fit_as_there_is_room_for() {
        let grid = Grid::new(2., 1., 1.);
        assert_eq!([1, 2, 5].map(|n| grid.span(n)), [2., 5., 14.]);
        assert_eq!([0., 2., 13.9, 14., 47.].map(|l| grid.fit(l)), [0, 1, 4, 5, 16]);
        assert_eq!(Grid::new(3., 0., 1.).span(14), 42.);
    }
}
