//! Tests of `grid/view.rs`.

use super::{sheet_rows, Sparse};
use crate::geometry::Point;
use crate::grid::{Area, CellPos, CellRange, GridHit, GridView, LineSizes, Pane, UniformLines};

fn uniform(count: usize, size: f64) -> UniformLines {
    UniformLines { count, size }
}

fn cell(row: usize, col: usize) -> CellPos {
    CellPos::new(row, col)
}

/// 100 rows of 20 by 26 columns of 50 in 400 x 300, headers 40 x 20, two rows
/// and one column frozen, scrolled 75 right and 30 down.
fn with_view(check: impl FnOnce(GridView<'_, UniformLines, UniformLines>)) {
    let (rows, cols) = (uniform(100, 20.0), uniform(26, 50.0));
    let mut view = GridView::new(&rows, &cols, 400.0, 300.0);
    (view.header_w, view.header_h) = (40.0, 20.0);
    (view.frozen_rows, view.frozen_cols) = (2, 1);
    view.scroll = (75.0, 30.0);
    check(view);
}

#[test]
fn areas_and_spans() {
    with_view(|v| {
        assert_eq!((v.frozen_w(), v.frozen_h()), (50.0, 40.0));
        assert_eq!(v.cells(), Area::new(40.0, 20.0, 400.0, 300.0));
        assert_eq!(v.scrolled(), Area::new(90.0, 60.0, 400.0, 300.0));
        assert_eq!(v.cell(cell(0, 0)), Area::new(40.0, 20.0, 90.0, 40.0));
        // The last frozen column ends where it is painted, not where the
        // next one starts.
        assert_eq!(v.col_span(0), (40.0, 90.0));
        assert_eq!(v.col_span(1), (15.0, 65.0));
        assert_eq!(v.row_span(1), (40.0, 60.0));
        assert_eq!(v.row_span(2), (30.0, 50.0));
        let block = CellRange::new(cell(6, 2), cell(5, 4));
        assert_eq!(block.first, cell(5, 2));
        assert_eq!(v.range(block), Area::new(65.0, 90.0, 215.0, 130.0));
    });
}

#[test]
fn hits() {
    with_view(|v| {
        let hit = |x, y| v.hit(Point::new(x, y));
        assert_eq!(hit(0.0, 0.0), Some(GridHit::Corner));
        assert_eq!(hit(39.0, 19.0), Some(GridHit::Corner));
        assert_eq!(hit(39.0, 20.0), Some(GridHit::RowHeader(0)));
        assert_eq!(hit(5.0, 60.0), Some(GridHit::RowHeader(3)));
        assert_eq!(hit(40.0, 5.0), Some(GridHit::ColHeader(0)));
        assert_eq!(hit(90.0, 5.0), Some(GridHit::ColHeader(2)));
        assert_eq!(hit(40.0, 20.0), Some(GridHit::Cell(cell(0, 0))));
        // Either side of the frozen edges, rows at 60 and columns at 90.
        assert_eq!(hit(89.0, 59.0), Some(GridHit::Cell(cell(1, 0))));
        assert_eq!(hit(90.0, 60.0), Some(GridHit::Cell(cell(3, 2))));
        // A shared edge is the next line's.
        assert_eq!(hit(114.0, 69.0), Some(GridHit::Cell(cell(3, 2))));
        assert_eq!(hit(115.0, 70.0), Some(GridHit::Cell(cell(4, 3))));
        for (x, y) in [(-1.0, 50.0), (50.0, -1.0), (400.0, 50.0), (50.0, 300.0)] {
            assert_eq!(hit(x, y), None, "({x}, {y})");
        }
    });
}

#[test]
fn past_the_last_line_is_no_cell_but_has_a_nearest() {
    let (rows, cols) = (uniform(3, 20.0), uniform(2, 50.0));
    let mut v = GridView::new(&rows, &cols, 400.0, 300.0);
    (v.header_w, v.header_h) = (40.0, 20.0);
    let hit = |x, y| v.hit(Point::new(x, y));
    let nearest = |x, y| v.nearest_cell(Point::new(x, y));
    assert_eq!(hit(139.0, 79.0), Some(GridHit::Cell(cell(2, 1))));
    assert_eq!(hit(140.0, 79.0), None);
    assert_eq!(hit(139.0, 80.0), None);
    assert_eq!(hit(5.0, 80.0), None);
    assert_eq!(hit(140.0, 5.0), None);
    assert_eq!(nearest(500.0, 500.0), Some(cell(2, 1)));
    assert_eq!(nearest(-50.0, -50.0), Some(cell(0, 0)));
    assert_eq!(nearest(100.0, 5.0), Some(cell(0, 1)), "over a header");
    assert_eq!(nearest(f64::NAN, 25.0), Some(cell(0, 0)));
}

#[test]
fn panes_scrolled_part_first() {
    with_view(|v| {
        let pane = |rows, cols, clip| Pane { rows, cols, clip };
        assert_eq!(
            v.panes(),
            [
                // Content 70..310 down, 125..435 right.
                pane(3..16, 2..9, Area::new(90.0, 60.0, 400.0, 300.0)),
                pane(3..16, 0..1, Area::new(40.0, 60.0, 90.0, 300.0)),
                pane(0..2, 2..9, Area::new(90.0, 20.0, 400.0, 60.0)),
                pane(0..2, 0..1, Area::new(40.0, 20.0, 90.0, 60.0)),
            ]
        );
    });
}

/// A line that starts on the far edge is not in view.
#[test]
fn panes_end_at_the_far_edge() {
    let (rows, cols) = (uniform(100, 20.0), uniform(3, 50.0));
    let panes = GridView::new(&rows, &cols, 400.0, 200.0).panes();
    assert_eq!(panes.len(), 1);
    assert_eq!(
        (panes[0].rows.clone(), panes[0].cols.clone()),
        (0..10, 0..3)
    );
}

#[test]
fn a_frozen_part_larger_than_the_window() {
    let (rows, cols) = (uniform(100, 20.0), uniform(26, 50.0));
    let mut v = GridView::new(&rows, &cols, 120.0, 50.0);
    (v.frozen_rows, v.frozen_cols) = (1_000, 1);
    let panes = v.panes();
    assert_eq!(panes.len(), 2, "no room for scrolled rows");
    assert!(panes
        .iter()
        .all(|p| p.rows == (0..3) && p.clip.bottom == 50.0));
    assert!(v.scrolled().is_empty());
    assert_eq!(v.max_scroll().1, 0.0);
}

#[test]
fn empty_and_all_hidden_grids() {
    let some = uniform(5, 20.0);
    for none in [uniform(0, 20.0), uniform(5, 0.0)] {
        let mut v = GridView::new(&none, &some, 200.0, 100.0);
        (v.header_w, v.header_h, v.frozen_rows) = (40.0, 20.0, 2);
        assert_eq!(v.panes(), []);
        assert_eq!(v.hit(Point::new(50.0, 50.0)), None);
        assert_eq!(v.hit(Point::new(50.0, 5.0)), Some(GridHit::ColHeader(0)));
        assert_eq!(v.nearest_cell(Point::new(50.0, 50.0)), None);
        assert_eq!(v.max_scroll(), (0.0, 0.0));
        assert_eq!(v.scroll_to(cell(3, 1).into()), (0.0, 0.0));
        assert!(v.cell(cell(3, 1)).is_empty());
    }
}

#[test]
fn scroll_to_moves_as_little_as_it_can() {
    with_view(|v| {
        // In view are rows 3.5 to 15.5 and columns 2.5 to 8.7.
        assert_eq!(v.scroll_to(cell(8, 5).into()), (75.0, 30.0), "in view");
        assert_eq!(v.scroll_to(cell(2, 1).into()), (0.0, 0.0), "back");
        // Row 20 ends 420 down; the scrolled part ends 280 below row 0.
        assert_eq!(v.scroll_to(cell(20, 10).into()), (190.0, 140.0), "on");
        assert_eq!(v.scroll_to(cell(0, 0).into()), (75.0, 30.0), "frozen");
        assert_eq!(v.scroll_to(cell(99, 0).into()), (75.0, 1720.0));
        assert_eq!(v.max_scroll(), (940.0, 1720.0));
        // Too large to fit: its start.
        let block = CellRange::new(cell(10, 3), cell(60, 20));
        assert_eq!(v.scroll_to(block), (100.0, 160.0));
    });
}

/// Scrolling to a line always leaves it whole in view.
#[test]
fn scroll_to_shows_the_line() {
    let rows = Sparse::new(1 << 20, 20.0, [(5, 0.0), (6, 77.0), (900, 0.0)]);
    let cols = uniform(16_384, 64.0);
    for (zoom, scale) in [(1.0, 1.0), (1.3, 2.0), (0.37, 1.5)] {
        let mut v = GridView::new(&rows, &cols, 500.0, 400.0);
        (v.header_w, v.header_h, v.frozen_rows) = (40.0, 20.0, 3);
        (v.zoom, v.scale) = (zoom, scale);
        for row in [3, 6, 901, (1 << 20) - 1, 500_000, 4] {
            v.scroll = v.scroll_to(cell(row, 7).into());
            let (at, view) = (v.cell(cell(row, 7)), v.scrolled());
            assert!(at.top >= view.top - 1e-6 && at.bottom <= view.bottom + 1e-6);
            let shown = v.panes();
            assert!(shown[0].rows.contains(&row), "{row} at {zoom}");
        }
    }
}

/// Edges are whole device pixels, neighbours share them, and each pixel hits
/// the line painted on it: also where rounding moved an edge.
#[test]
fn pixels_hit_the_line_painted_there() {
    let rows = Sparse::new(1 << 20, 20.3, [(2, 0.0), (3, 0.0), (4, 11.7)]);
    let cols = [33.3, 0.0, 21.1, 0.2, 0.2, 47.9, 15.5];
    for (zoom, scale) in [(1.0, 1.0), (1.0, 2.0), (0.9, 1.0), (1.37, 1.5), (0.1, 1.0)] {
        // Where the device pixels from one position up to another are.
        let pixels = |from: f64, to: f64| {
            let (from, to) = ((from * scale).round(), (to * scale).round());
            (from as i64..to as i64).map(move |pixel| pixel as f64 / scale)
        };
        for scroll in [0.0_f64, 9.0, 30.0, 12_000.0] {
            let scroll = (scroll * scale).round() / scale;
            let mut v = GridView::new(&rows, &cols[..], 300.0, 240.0);
            (v.header_w, v.header_h) = (30.0, 18.0);
            (v.frozen_rows, v.frozen_cols) = (1, 1);
            (v.zoom, v.scale, v.scroll) = (zoom, scale, (0.0, scroll));
            for pane in v.panes() {
                let mut last = None;
                for (row, top, bottom) in v.row_spans(pane.rows.clone()) {
                    assert_eq!((top, bottom), v.row_span(row));
                    assert!(((top * scale).round() - top * scale).abs() < 1e-6);
                    assert!(last.is_none_or(|l| l == top), "no gap");
                    last = Some(bottom);
                    let clip = pane.clip;
                    for y in pixels(top.max(clip.top), bottom.min(clip.bottom)) {
                        assert_eq!(v.hit(Point::new(0.0, y)), Some(GridHit::RowHeader(row)));
                    }
                }
                for (col, left, right) in v.col_spans(pane.cols.clone()) {
                    let clip = pane.clip;
                    for x in pixels(left.max(clip.left), right.min(clip.right)) {
                        assert_eq!(v.hit(Point::new(x, 0.0)), Some(GridHit::ColHeader(col)));
                    }
                }
            }
        }
    }
}

/// The end of a sheet, past a million hidden rows.
#[test]
fn the_far_corner_of_a_sheet() {
    let (rows, cols) = (sheet_rows(), uniform(16_384, 64.0));
    let mut v = GridView::new(&rows, &cols, 640.0, 200.0);
    v.scroll = v.max_scroll();
    assert_eq!(v.scroll, (16_374.0 * 64.0, rows.total() - 200.0));
    let last = cell(rows.count() - 1, 16_383);
    assert_eq!(v.hit(Point::new(639.0, 199.0)), Some(GridHit::Cell(last)));
    assert_eq!(v.cell(last), Area::new(576.0, 180.0, 640.0, 200.0));
    assert_eq!(v.panes()[0].rows, rows.count() - 10..rows.count());
    // Scrolled back over the hidden run: rows 9 and 1,000,000 are neighbours.
    v.scroll = (0.0, 200.0);
    let shown: Vec<usize> = v
        .row_spans(v.panes()[0].rows.clone())
        .map(|(row, ..)| row)
        .collect();
    assert_eq!(shown[..4], [8, 9, 1_000_000, 1_000_001]);
}

/// Windows and headers need not end on whole device pixels; scroll positions
/// do, and still show what they are asked to.
#[test]
fn scroll_positions_are_whole_device_pixels() {
    let (rows, cols) = (uniform(100, 20.3), uniform(40, 51.7));
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for (width, height, header) in [(501.0, 333.0, 21.0), (500.4, 333.3, 20.7)] {
            let mut v = GridView::new(&rows, &cols, width, height);
            (v.header_w, v.header_h, v.scale) = (header, header, scale);
            (v.frozen_rows, v.frozen_cols) = (2, 1);
            let whole = |at: f64| ((at * scale).round() - at * scale).abs() < 1e-6;
            let max = v.max_scroll();
            assert!(whole(max.0) && whole(max.1), "{max:?} at {scale}");
            for line in [99, 50, 2, 3, 30, 31, 17, 39, 70, 98] {
                let at = cell(line, line.min(39));
                v.scroll = v.scroll_to(at.into());
                assert!(whole(v.scroll.0) && whole(v.scroll.1), "{:?}", v.scroll);
                assert!(v.scroll.0 <= max.0 && v.scroll.1 <= max.1);
                let (area, view) = (v.cell(at), v.scrolled());
                assert!(area.top >= view.top - 1e-6 && area.bottom <= view.bottom + 1e-6);
                assert!(area.left >= view.left - 1e-6 && area.right <= view.right + 1e-6);
                assert_eq!(v.scroll_to(at.into()), v.scroll, "already in view");
            }
            v.scroll = max;
            let last = v.cell(cell(99, 39));
            assert!(last.bottom <= height + 1e-6 && last.right <= width + 1e-6);
        }
    }
}

/// Lines can be too thin for a pixel of their own. The frozen part has frozen
/// lines only, whichever ones share its far edge.
#[test]
fn thin_lines_do_not_join_the_frozen_part() {
    let (rows, cols) = (uniform(100, 3.0), uniform(10, 500.0));
    let mut v = GridView::new(&rows, &cols, 200.0, 20.0);
    (v.zoom, v.frozen_rows) = (0.1, 5);
    // Edges at 0, 0, 1, 1, 1, 2 (row 5), 2, 2, 2, 3, ...
    let panes = v.panes();
    assert_eq!(panes[1].clip, Area::new(0.0, 0.0, 200.0, 2.0));
    assert_eq!(panes[1].rows, 1..5);
    assert_eq!(panes[0].rows, 8..65, "row 65 starts on the far edge");
}

#[test]
fn header_bands_match_the_panes_and_need_no_other_axis() {
    with_view(|v| {
        let rows: Vec<_> = v.row_bands().collect();
        let cols: Vec<_> = v.col_bands().collect();
        assert_eq!(rows, [(3..16, 60.0, 300.0), (0..2, 20.0, 60.0)]);
        assert_eq!(cols, [(2..9, 90.0, 400.0), (0..1, 40.0, 90.0)]);
        let panes: Vec<_> = v.panes().into_iter().map(|p| (p.rows, p.cols)).collect();
        let crossed: Vec<_> = rows
            .iter()
            .flat_map(|r| cols.iter().map(|c| (r.0.clone(), c.0.clone())))
            .collect();
        assert_eq!(panes, crossed);
    });
    let (rows, cols) = (uniform(10, 0.0), uniform(10, 50.0));
    let view = GridView::new(&rows, &cols, 120.0, 100.0);
    assert_eq!(view.panes(), []);
    assert_eq!(view.row_bands().count(), 0);
    assert_eq!(view.col_bands().collect::<Vec<_>>(), [(0..3, 0.0, 120.0)]);
    assert_eq!(view.nearest_cell(Point::new(70.0, 10.0)), None);
    assert_eq!(view.nearest_row(10.0), None);
    assert_eq!(view.nearest_col(70.0), Some(1));
    assert_eq!(view.nearest_col(900.0), Some(9));
}
