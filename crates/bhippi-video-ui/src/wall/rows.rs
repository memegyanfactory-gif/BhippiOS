//! Rows of one height, filled from side to side, with every video in its own
//! shape.

/// Between two videos.
pub const GAP: f32 = 14.;

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// Which of them.
    pub film: usize,
    pub left: f32,
    pub wide: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub top: f32,
    /// Of the pictures; what is written comes below.
    pub high: f32,
    pub cells: Vec<Cell>,
}

/// Lays videos of these shapes (width by height) into rows of about this
/// height. `below` is what each row takes under its pictures.
pub fn rows(shapes: &[f32], wide: f32, target: f32, below: f32) -> Vec<Row> {
    let (mut all, mut top, mut first) = (Vec::<Row>::new(), 0.0, 0);
    let mut sum = 0.0;
    for i in 0..shapes.len() {
        let shape = |i: usize| shapes[i].clamp(0.4, 4.0);
        sum += shape(i);
        let gaps = GAP * (i - first) as f32;
        let full = sum * target + gaps >= wide;
        if !full && i + 1 < shapes.len() {
            continue;
        }
        // The last one is not stretched, and not higher than those above it.
        let like = all.last().map_or(target, |row| row.high.min(target));
        let high = if full { (wide - gaps) / sum } else { like }.max(1.0);
        let mut left = 0.0;
        let cells = (first..=i).map(|film| {
            let cell = Cell { film, left, wide: (high * shape(film)).floor() };
            left += high * shape(film) + GAP;
            cell
        });
        let row = Row { top, high: high.round(), cells: cells.collect() };
        top += row.high + below;
        all.push(row);
        (first, sum) = (i + 1, 0.0);
    }
    all
}

/// How high rows are in a place this wide.
pub fn target(wide: f32) -> f32 {
    (wide * 0.2).clamp(132., 196.)
}

/// Which rows are seen between these two heights.
pub fn seen(rows: &[Row], from: f32, to: f32, below: f32) -> std::ops::Range<usize> {
    let first = rows.partition_point(|r| r.top + r.high + below < from);
    let end = rows.partition_point(|r| r.top <= to);
    first..end.max(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_filled_from_side_to_side() {
        let shapes = [16. / 9., 16. / 9., 9. / 16., 1.0, 16. / 9., 2.35, 0.8, 16. / 9., 1.0];
        for wide in [380., 730., 1_100., 1_900.] {
            let all = rows(&shapes, wide, target(wide), 60.);
            let films: Vec<usize> =
                all.iter().flat_map(|r| r.cells.iter().map(|c| c.film)).collect();
            assert_eq!(films, (0..shapes.len()).collect::<Vec<_>>(), "each one once, in order");
            for (i, row) in all.iter().enumerate() {
                let last = row.cells.last().unwrap();
                let right = last.left + last.wide;
                assert!(right <= wide + 0.5, "{wide}: {right}");
                if i + 1 < all.len() {
                    assert!(right > wide - 2.0, "{wide}: a hole at the right, {right}");
                    assert!((all[i + 1].top - row.top - row.high - 60.).abs() < 0.01);
                }
                assert!(row.high <= target(wide) + 0.5 && row.high > 60., "{wide}: {}", row.high);
            }
        }
        assert!(rows(&[], 500., 150., 60.).is_empty());
        // One that is left over is not larger than the others.
        let all = rows(&[16. / 9.; 4], 1_008., target(1_008.), 60.);
        assert_eq!([all[0].cells.len(), all[1].cells.len()], [3, 1]);
        assert_eq!(all[0].high, all[1].high);
    }

    #[test]
    fn only_what_is_in_view_is_drawn() {
        let all = rows(&[16. / 9.; 60], 900., 180., 60.);
        assert_eq!(seen(&all, 0., 600., 60.).start, 0);
        let some = seen(&all, 1_000., 1_600., 60.);
        assert!(some.start > 2 && some.end - some.start < 5, "{some:?}");
        assert!(all[some.start].top <= 1_000. && all[some.end - 1].top <= 1_600.);
        assert_eq!(seen(&all, 1e6, 2e6, 60.), all.len()..all.len());
        assert_eq!(seen(&[], 0., 100., 60.), 0..0);
    }
}
