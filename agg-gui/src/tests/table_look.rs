//! `Table` characterization tests for what is painted behind and between the
//! cells: striping, rounded row bands, overlines, selection, hover and column
//! dividers. `table.rs` says what these tests are for; the fixture is
//! `table_fixtures.rs`.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use super::paint_recorder::{PaintRecorder, PathKind};
use super::table_fixtures::*;
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::widgets::table::{TableBuilder, TableRows};

const BANDS: [Color; 2] = [Color::rgb(1.0, 0.5, 0.0), Color::rgb(0.0, 0.5, 1.0)];
const STRIPE: Color = Color::rgba(0.5, 0.5, 0.5, 0.07);

fn table(rows: TableRows, configure: impl FnOnce(TableBuilder) -> TableBuilder) -> TableHarness {
    TableHarness::configured(rows, fitted_columns(), configure)
}

/// The colours filled behind `row`, all with paths of `kind`.
fn colors(rec: &PaintRecorder, row: usize, kind: PathKind) -> Vec<Color> {
    let fills = fills_behind(rec, row).expect("the row is painted");
    assert!(fills.iter().all(|op| op.kind == kind));
    fills.iter().map(|op| op.color).collect()
}

fn hover_tint(rec: &PaintRecorder) -> Color {
    let accent = rec.visuals().accent;
    Color::rgba(accent.r, accent.g, accent.b, 0.10)
}

// ── Striping ────────────────────────────────────────────────────────────────

#[test]
fn plain_rows_have_nothing_behind_them() {
    let rec = table(uniform(50, 20.0), |b| b).record();
    for row in 0..=9 {
        assert_eq!(colors(&rec, row, PathKind::Rect), []);
    }
}

/// Even rows by index are striped, whichever row is on top.
#[test]
fn stripes_follow_the_row_index() {
    for (spec, offset, shown) in [
        (uniform(50, 20.0), 0.0, 0..=9),
        (uniform(50, 20.0), 30.0, 1..=11),
        (varying(40), 60.0, 3..=10),
    ] {
        let mut t = table(spec, |b| b.striped(true));
        t.scroll_to_offset(offset);
        let rec = t.record();
        for row in shown {
            let expected: &[Color] = if row % 2 == 0 { &[STRIPE] } else { &[] };
            assert_eq!(colors(&rec, row, PathKind::Rect), expected, "row {row}");
        }
    }
}

// ── Row bands ───────────────────────────────────────────────────────────────

/// Bands alternate by row index, span all columns, and replace stripes and
/// column dividers.
#[test]
fn bands_follow_the_row_index_and_replace_stripes_and_dividers() {
    for extend in [false, true] {
        for (spec, offset, shown) in [
            (uniform(50, 20.0), 30.0, 1..=11),
            (varying(40), 60.0, 3..=10),
        ] {
            let mut t = table(spec, |b| b.striped(true).row_bands(BANDS, 6.0, extend));
            t.scroll_to_offset(offset);
            let rec = t.record();
            for row in shown.clone() {
                assert_eq!(colors(&rec, row, PathKind::RoundedRect), [BANDS[row % 2]]);
                let bounds = fills_behind(&rec, row).unwrap()[0].bounds.unwrap();
                assert_eq!((bounds.0, bounds.2), (0.0, W));
            }
            assert_eq!(dividers(&rec), []);
        }
    }
}

/// `(bottom, top)` of the bands painted past the rows, before any row.
fn bands_past_the_rows(t: &mut TableHarness) -> Vec<(Color, f64, f64)> {
    let rec = t.record();
    let rows = t.rows.borrow().count();
    let content = t.rows.borrow().total_height();
    rec.fills
        .iter()
        .filter(|op| op.kind == PathKind::RoundedRect && BANDS.contains(&op.color))
        .filter_map(|op| op.bounds.map(|b| (op.color, b.1, b.3)))
        .filter(|(_, _, top)| rows == 0 || *top <= BODY_H - content)
        .collect()
}

#[test]
fn extended_bands_continue_below_uniform_rows() {
    let mut t = table(uniform(3, 30.0), |b| b.row_bands(BANDS, 6.0, true));
    assert_eq!(t.painted_rows(3), [0, 1, 2], "no cells past the rows");
    // Rows end 90 px down; the last band is cut by the window.
    assert_eq!(
        bands_past_the_rows(&mut t),
        [
            (BANDS[1], 80.0, 110.0),
            (BANDS[0], 50.0, 80.0),
            (BANDS[1], 20.0, 50.0),
            (BANDS[0], -10.0, 20.0),
        ]
    );
    *t.rows.borrow_mut() = uniform(0, 100.0);
    t.layout();
    assert_eq!(
        bands_past_the_rows(&mut t),
        [(BANDS[0], 100.0, 200.0), (BANDS[1], 0.0, 100.0)],
        "with no rows at all"
    );
}

#[test]
fn bands_do_not_extend_when_off_varying_or_full() {
    let mut off = table(uniform(3, 30.0), |b| b.row_bands(BANDS, 6.0, false));
    assert_eq!(bands_past_the_rows(&mut off), []);
    let mut mixed = table(varying(4), |b| b.row_bands(BANDS, 6.0, true));
    assert_eq!(bands_past_the_rows(&mut mixed), [], "varying heights");
    let mut full = table(uniform(10, 20.0), |b| b.row_bands(BANDS, 6.0, true));
    assert_eq!(bands_past_the_rows(&mut full), [], "rows fill the window");
    let mut thin = table(uniform(3, 0.5), |b| b.row_bands(BANDS, 6.0, true));
    assert_eq!(bands_past_the_rows(&mut thin), [], "rows under a pixel");
}

#[test]
fn extended_bands_scroll_sideways_with_the_columns() {
    let mut t = TableHarness::configured(uniform(2, 50.0), wide_columns(), |b| {
        b.row_bands(BANDS, 6.0, true)
    });
    t.scroll_right(160.0);
    let rec = t.record();
    let sides: Vec<_> = rec
        .fills
        .iter()
        .filter(|op| BANDS.contains(&op.color))
        .map(|op| op.bounds.map(|b| (b.0, b.2)))
        .collect();
    assert_eq!(sides, [Some((-160.0, 440.0)); 4], "two empty, two rows");
}

// ── Overlines and dividers ──────────────────────────────────────────────────

/// An accent line along the top edge of each row the predicate names.
#[test]
fn overlines_run_along_the_top_of_their_rows() {
    // Uniform rows 0, 3, 6, 9 and varying rows 0, 3, 6 are in view.
    for (spec, tops) in [
        (uniform(50, 20.0), vec![0.0, 60.0, 120.0, 180.0]),
        (varying(40), vec![0.0, 60.0, 140.0]),
    ] {
        let mut t = table(spec, |b| b.overline_pred(Box::new(|row| row % 3 == 0)));
        let rec = t.record();
        let accent = rec.visuals().accent;
        let lines: Vec<_> = rec
            .strokes
            .iter()
            .filter(|op| op.color == accent)
            .filter_map(|op| op.bounds)
            .collect();
        let expected: Vec<_> = tops
            .iter()
            .map(|top| (0.0, BODY_H - top, W, BODY_H - top))
            .collect();
        assert_eq!(lines, expected);
    }
}

/// `(x, bottom, top)` of the lines between columns in the body.
fn dividers(rec: &PaintRecorder) -> Vec<(f64, f64, f64)> {
    let s = rec.visuals().separator;
    let color = Color::rgba(s.r, s.g, s.b, 0.4);
    rec.strokes
        .iter()
        .filter(|op| op.color == color)
        .filter_map(|op| op.bounds.map(|b| (b.0, b.1, b.3)))
        .collect()
}

/// Dividers run between columns, down to the last row and no further.
#[test]
fn dividers_span_the_visible_rows() {
    let mut t = table(uniform(50, 20.0), |b| b);
    t.scroll_to_offset(30.0);
    assert_eq!(
        dividers(&t.record()),
        [(100.0, 0.0, BODY_H), (160.0, 0.0, BODY_H)]
    );
    let mut t = table(uniform(3, 20.0), |b| b);
    assert_eq!(
        dividers(&t.record()),
        [(100.0, 140.0, BODY_H), (160.0, 140.0, BODY_H)]
    );
}

// ── Selection and hover ─────────────────────────────────────────────────────

/// A selected row is filled with the selection colour instead of its stripe
/// or band, and its cells are told.
#[test]
fn selected_rows_are_filled_and_their_cells_told() {
    for spec in [uniform(50, 20.0), varying(40)] {
        for banded in [false, true] {
            let mut t = table(spec.clone(), |b| {
                let b = b
                    .striped(true)
                    .selection_pred(Box::new(|r| r == 2 || r == 5));
                if banded {
                    b.row_bands(BANDS, 6.0, false)
                } else {
                    b
                }
            });
            let cells = t.paint();
            assert!(cells
                .iter()
                .all(|c| c.selected == (c.row == 2 || c.row == 5)));
            assert_eq!(cells.iter().filter(|c| c.selected).count(), 6);
            let rec = t.record();
            let selection = rec.visuals().selection_bg;
            let kind = if banded {
                PathKind::RoundedRect
            } else {
                PathKind::Rect
            };
            assert_eq!(colors(&rec, 2, kind), [selection]);
            assert_eq!(colors(&rec, 5, kind), [selection]);
            let other = if banded { BANDS[0] } else { STRIPE };
            assert_eq!(colors(&rec, 4, kind), [other]);
        }
    }
}

/// `selection` takes a live set of row indices.
#[test]
fn selection_set_is_read_on_every_paint() {
    let set = Rc::new(RefCell::new(HashSet::from([1])));
    let shared = Rc::clone(&set);
    let mut t = table(uniform(5, 20.0), |b| b.selection(shared));
    let mut selected = || -> Vec<usize> {
        let cells = t.paint();
        cells
            .iter()
            .filter(|c| c.selected && c.col == 0)
            .map(|c| c.row)
            .collect()
    };
    assert_eq!(selected(), [1]);
    *set.borrow_mut() = HashSet::from([0, 4]);
    assert_eq!(selected(), [0, 4]);
}

/// The hover tint goes over a stripe or band. A selected row gets none: the
/// selection colour stands alone.
#[test]
fn hover_tints_over_stripes_but_not_over_selection() {
    for banded in [false, true] {
        let mut t = table(uniform(50, 20.0), |b| {
            let b = b.striped(true).selection_pred(Box::new(|r| r == 2));
            if banded {
                b.row_bands(BANDS, 6.0, false)
            } else {
                b
            }
        });
        let (kind, under) = if banded {
            (PathKind::RoundedRect, BANDS[0])
        } else {
            (PathKind::Rect, STRIPE)
        };
        t.move_in_body(50.0, 90.0);
        let rec = t.record();
        assert_eq!(colors(&rec, 4, kind), [under, hover_tint(&rec)]);
        t.move_in_body(50.0, 50.0);
        let rec = t.record();
        assert_eq!(colors(&rec, 2, kind), [rec.visuals().selection_bg]);
        assert_eq!(rec.fills_with(hover_tint(&rec)), 0);
    }
}
