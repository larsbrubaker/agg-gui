//! Lines kept apart by [`LineSizes::space_before`]: what is painted, hit and scrolled to.

use crate::geometry::Point;
use crate::grid::{
    lines_in, move_cell, CellPos, GridHit, GridView, LineSizes, Motion, UniformLines,
};

/// Sizes with space before some lines and after the last, added up line by line.
struct Spaced(Vec<(f64, f64)>, f64);

impl LineSizes for Spaced {
    fn count(&self) -> usize {
        self.0.len()
    }

    fn start(&self, line: usize) -> f64 {
        let before = self.0.iter().take(line).map(|(space, size)| space + size);
        before.sum::<f64>() + self.space_before(line)
    }

    fn size(&self, line: usize) -> f64 {
        self.0.get(line).map_or(0.0, |l| l.1)
    }

    fn space_before(&self, line: usize) -> f64 {
        self.0.get(line).map_or(self.1, |l| l.0)
    }

    fn at(&self, pos: f64) -> Option<usize> {
        if pos.is_nan() || pos < 0.0 {
            return None;
        }
        (0..self.count()).find(|&l| self.size(l) > 0.0 && pos < self.start(l) + self.size(l))
    }
}

/// Space before the first line, before one after a hidden run, and before a thin one.
fn pages() -> Spaced {
    let lines = vec![
        (12.0, 20.0),
        (0.0, 20.3),
        (0.0, 0.0),
        (0.0, 0.0),
        (31.7, 20.0),
        (0.0, 7.1),
        (40.0, 0.4),
        (0.0, 20.0),
        (9.0, 60.0),
    ];
    Spaced(lines, 25.0)
}

#[test]
fn space_is_walked_over() {
    let lines = pages();
    let sized: Vec<usize> = lines_in(&lines, 0.0, f64::MAX).map(|s| s.line).collect();
    assert_eq!(sized, [0, 1, 4, 5, 6, 7, 8]);
    // A span that begins in the space takes the line after it, one that ends there does not.
    let among = |from, to| {
        lines_in(&lines, from, to)
            .map(|s| s.line)
            .collect::<Vec<_>>()
    };
    assert_eq!(among(60.0, 90.0), [4]);
    assert_eq!(among(40.0, 60.0), [1]);
    assert_eq!(among(60.0, 70.0), [0; 0]);
}

/// Each device pixel is on the line painted there or, between two, on none; and the lines and the
/// space between them leave no pixel out.
#[test]
fn pixels_hit_the_line_painted_there_and_none_in_the_space() {
    let rows = pages();
    let cols = UniformLines {
        count: 3,
        size: 40.0,
    };
    for (zoom, scale) in [(1.0, 1.0), (1.0, 2.0), (0.9, 1.0), (1.37, 1.5), (0.4, 1.0)] {
        for (scroll, frozen) in [
            (0.0_f64, 0),
            (15.0, 0),
            (55.0, 0),
            (80.0, 2),
            (30.0, 4),
            (190.0, 0),
        ] {
            let mut v = GridView::new(&rows, &cols, 200.0, 110.0);
            (v.header_w, v.header_h, v.frozen_rows) = (30.0, 18.0, frozen);
            (v.zoom, v.scale) = (zoom, scale);
            v.scroll = (0.0, (scroll * scale).round() / scale);
            let painted: Vec<(usize, f64, f64)> = v
                .row_bands()
                .collect::<Vec<_>>()
                .into_iter()
                .flat_map(|(rows, top, bottom)| {
                    v.row_spans(rows)
                        .map(|(row, a, b)| (row, a.max(top), b.min(bottom)))
                        .collect::<Vec<_>>()
                })
                .collect();
            for &(row, top, bottom) in &painted {
                let whole = v.row_span(row);
                assert!(whole.0 <= top && bottom <= whole.1);
            }
            for pixel in (18.0 * scale) as i64..(110.0 * scale) as i64 {
                let y = pixel as f64 / scale;
                let here = painted
                    .iter()
                    .find(|(_, top, bottom)| *top <= y + 1e-9 && y + 1e-9 < *bottom)
                    .map(|p| GridHit::RowHeader(p.0));
                let hit = v.hit(Point::new(0.0, y));
                assert_eq!(hit, here, "at {y}, {zoom} {scale} {scroll} {frozen}");
            }
        }
    }
}

#[test]
fn the_nearest_line_to_a_position_between_two_is_the_nearer_one() {
    let rows = pages();
    let cols = [50.0];
    let v = GridView::new(&rows, &cols[..], 100.0, 300.0);
    // Row 1 ends at 52.3 and row 4 starts at 84.
    assert_eq!(v.nearest_row(55.0), Some(1));
    assert_eq!(v.nearest_row(80.0), Some(4));
    assert_eq!(v.nearest_row(2.0), Some(0), "nothing before it");
    assert_eq!(v.nearest_row(299.0), Some(8));
    assert_eq!(v.hit(Point::new(10.0, 60.0)), None);
}

#[test]
fn scrolling_to_a_line_leaves_out_the_space_after_it() {
    let rows = pages();
    let cols = [50.0];
    let mut v = GridView::new(&rows, &cols[..], 100.0, 50.0);
    // Row 1 ends at 52.3, on the 52nd pixel.
    assert_eq!(v.scroll_to(CellPos::new(1, 0).into()).1, 2.0);
    v.scroll = (0.0, 100.0);
    // Back to row 4, from 84 to 104, with as much of the space before it as there is room for.
    assert_eq!(v.scroll_to(CellPos::new(4, 0).into()).1, 54.0);
    v.height = 200.0;
    assert_eq!(v.scroll_to(CellPos::new(4, 0).into()).1, 52.0);
    assert_eq!(v.scroll_to(CellPos::new(0, 0).into()).1, 0.0);
    v.height = 50.0;
    assert_eq!(v.max_scroll().1, (rows.total() - 50.0).ceil());
    // The last line can be scrolled to without the space after it, and past it.
    let last = v.scroll_to(CellPos::new(8, 0).into()).1;
    assert_eq!(last, rows.start(8).round());
    v.scroll = v.max_scroll();
    assert_eq!(v.row_span(8).1, 25.0);
    assert_eq!(v.hit(Point::new(10.0, 30.0)), None);
    assert_eq!(v.nearest_row(49.0), Some(8));
}

#[test]
fn frozen_lines_end_before_the_space_after_them() {
    let rows = pages();
    let cols = [50.0];
    let mut v = GridView::new(&rows, &cols[..], 100.0, 200.0);
    v.frozen_rows = 2;
    assert_eq!(v.frozen_h(), 52.0);
    assert_eq!(v.row_span(4).0, 84.0, "the space scrolls with the rest");
    v.scroll = (0.0, 32.0);
    assert_eq!(v.row_span(4).0, 52.0);
}

#[test]
fn a_window_on_nothing_but_space_has_no_lines() {
    let rows = pages();
    let cols = [50.0];
    let mut v = GridView::new(&rows, &cols[..], 100.0, 20.0);
    v.scroll = (0.0, 55.0);
    assert_eq!(v.panes(), []);
    assert_eq!(v.nearest_row(0.0), Some(1));
}

#[test]
fn a_cursor_steps_over_space() {
    let (rows, cols) = (pages(), [50.0]);
    let moved = |row, motion| {
        let from = CellPos::new(row, 0);
        move_cell(from, motion, &rows, &cols[..], 45.0).map(|c| c.row)
    };
    assert_eq!(moved(1, Motion::Down), Some(4));
    assert_eq!(moved(4, Motion::Up), Some(1));
    assert_eq!(moved(1, Motion::PageDown), Some(4));
    assert_eq!(
        moved(8, Motion::PageUp),
        Some(6),
        "the space goes with row 6"
    );
}
