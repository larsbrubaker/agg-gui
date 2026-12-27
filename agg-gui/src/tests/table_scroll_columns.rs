//! `Table` characterization tests for scrolling to a row, header clicks and
//! column resizing. The rows themselves are covered by `table.rs`, which says
//! what these tests are for; the fixture is `table_fixtures.rs`.

use super::table_fixtures::*;
use crate::widgets::table::{TableColumn, TableRows, MIN_COL_W};

// ── scroll_to_row_cell ──────────────────────────────────────────────────────

/// Ask for `row`, lay out, and return the offset it settles at.
fn offset_for(t: &mut TableHarness, row: usize) -> f64 {
    t.scroll_to.set(Some(row));
    t.layout();
    assert_eq!(t.scroll_to.get(), None, "the request is taken");
    t.offset.get()
}

/// The row goes to the top, as far as the scroll range allows.
#[test]
fn scroll_to_uniform_row() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    assert_eq!(offset_for(&mut t, 25), 500.0, "middle");
    assert_eq!(t.painted_rows(3)[0], 25);
    assert_eq!(offset_for(&mut t, 0), 0.0, "first");
    assert_eq!(offset_for(&mut t, 40), 800.0, "last that reaches the top");
    assert_eq!(offset_for(&mut t, 49), 800.0, "last");
    assert_eq!(offset_for(&mut t, 3), 60.0);
    assert_eq!(offset_for(&mut t, 50), 800.0, "out of range: the last row");
    assert_eq!(offset_for(&mut t, usize::MAX), 800.0);
}

#[test]
fn scroll_to_varying_row() {
    let mut t = TableHarness::new(varying(40), fitted_columns());
    assert_eq!(offset_for(&mut t, 18), 440.0, "middle");
    assert_eq!(t.painted_rows(3)[0], 18);
    assert_eq!(offset_for(&mut t, 0), 0.0, "first");
    assert_eq!(offset_for(&mut t, 39), 800.0, "last");
    assert_eq!(offset_for(&mut t, 1), 10.0);
    assert_eq!(offset_for(&mut t, 40), 800.0, "out of range: the last row");
    assert_eq!(offset_for(&mut t, usize::MAX), 800.0);
}

/// Offsets settle on whole pixels, so a row with a fractional top can land
/// up to half a pixel off, and the row above it can still be painted.
#[test]
fn scroll_to_row_with_a_fractional_top() {
    let mut t = TableHarness::new(uniform(100, 18.3), fitted_columns());
    assert_eq!(offset_for(&mut t, 3), 55.0); // top 54.9
    assert_eq!(t.painted_rows(3)[0], 3);
    assert_eq!(offset_for(&mut t, 4), 73.0); // top 73.2
    assert_eq!(t.painted_rows(3)[0], 3);
}

/// A row already in view is still moved to the top, and a request leaves the
/// offset alone once served.
#[test]
fn scroll_to_row_happens_once() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    assert_eq!(offset_for(&mut t, 2), 40.0, "row 2 was already in view");
    t.scroll_to_offset(300.0);
    t.layout();
    assert_eq!(t.offset.get(), 300.0);
}

/// A table with no rows drops the request rather than keeping it for later.
#[test]
fn scroll_to_row_without_rows_is_dropped() {
    let mut t = TableHarness::new(uniform(0, 20.0), fitted_columns());
    assert_eq!(offset_for(&mut t, 5), 0.0);
    *t.rows.borrow_mut() = uniform(50, 20.0);
    t.layout();
    assert_eq!(t.offset.get(), 0.0);
}

#[test]
fn scroll_to_row_that_all_fits() {
    for spec in [
        uniform(4, 20.0),
        TableRows::Heterogeneous {
            heights: vec![10.0, 30.0, 20.0, 40.0],
        },
    ] {
        let mut t = TableHarness::new(spec, fitted_columns());
        assert_eq!(offset_for(&mut t, 3), 0.0);
    }
}

// ── Header clicks ───────────────────────────────────────────────────────────

/// `y` is Y-down in the window; the callback's is Y-up in the header cell.
#[test]
fn header_click_reports_column_and_local_position() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    t.click(30.0, 5.0);
    t.click(100.0, 5.0);
    t.click(200.0, 12.0);
    assert_eq!(
        *t.header_clicks.borrow(),
        [(0, 30.0, 17.0), (1, 0.0, 17.0), (2, 40.0, 10.0)]
    );
    assert!(t.clicks.borrow().is_empty(), "no row is clicked");
}

#[test]
fn header_click_while_scrolled_sideways() {
    let mut t = TableHarness::new(uniform(50, 20.0), wide_columns());
    t.scroll_right(160.0);
    t.click(30.0, 11.0);
    t.click(50.0, 11.0);
    t.click(250.0, 11.0);
    assert_eq!(
        *t.header_clicks.borrow(),
        [(0, 190.0, 11.0), (1, 10.0, 11.0), (2, 10.0, 11.0)]
    );
}

#[test]
fn header_click_right_of_the_last_column_reports_nothing() {
    let two_columns = fitted_columns().into_iter().take(2).collect(); // 160 px wide
    let mut t = TableHarness::new(uniform(5, 20.0), two_columns);
    t.click(159.0, 11.0);
    t.click(160.0, 11.0);
    t.click(250.0, 11.0);
    assert_eq!(*t.header_clicks.borrow(), [(1, 59.0, 11.0)]);
}

// ── Column resizing ─────────────────────────────────────────────────────────

/// Three columns sharing the window's width: 100 px each.
fn sharing_columns() -> Vec<TableColumn> {
    vec![TableColumn::remainder().resizable(true); 3]
}

fn drag(t: &mut TableHarness, from: f64, to: f64) {
    t.press(from, 11.0);
    t.move_to(to, 11.0);
    t.release(to, 11.0);
    t.layout();
}

/// Pressing an edge pins every column at its present width, so only the
/// dragged one changes: the others do not share the space it gives up.
#[test]
fn dragging_an_edge_resizes_its_column_and_pins_the_others() {
    let mut t = TableHarness::new(uniform(50, 20.0), sharing_columns());
    assert_eq!(t.painted_widths(), [100.0, 100.0, 100.0]);
    assert_eq!(*t.overrides.borrow(), [None, None, None]);

    t.press(100.0, 11.0);
    assert_eq!(*t.overrides.borrow(), [Some(100.0); 3], "on the press");
    t.move_to(130.0, 11.0);
    t.layout();
    assert_eq!(t.painted_widths(), [130.0, 100.0, 100.0], "while dragging");
    // The drag keeps the pointer wherever it goes, here over the rows.
    t.move_to(70.0, 150.0);
    t.layout();
    assert_eq!(t.painted_widths(), [70.0, 100.0, 100.0]);
    t.release(70.0, 150.0);
    t.move_to(20.0, 11.0);
    t.layout();
    assert_eq!(t.painted_widths(), [70.0, 100.0, 100.0], "after the drag");
    assert_eq!(
        *t.overrides.borrow(),
        [Some(70.0), Some(100.0), Some(100.0)]
    );
    assert!(t.clicks.borrow().is_empty());
    assert!(t.header_clicks.borrow().is_empty());
}

/// The width changes by the distance dragged, not to the pointer.
#[test]
fn drag_from_beside_the_edge_keeps_the_grab_distance() {
    let mut t = TableHarness::new(uniform(50, 20.0), sharing_columns());
    drag(&mut t, 197.0, 217.0);
    assert_eq!(t.painted_widths(), [100.0, 120.0, 100.0]);
}

/// Four pixels either side of the edge grab it; past that the press is an
/// ordinary header click.
#[test]
fn resize_grab_zone() {
    for (x, grabbed) in [(95.0, false), (96.0, true), (104.0, true), (105.0, false)] {
        let mut t = TableHarness::new(uniform(50, 20.0), sharing_columns());
        t.click(x, 11.0);
        assert_eq!(t.header_clicks.borrow().is_empty(), grabbed, "at {x}");
        assert_eq!(t.overrides.borrow()[0].is_some(), grabbed, "at {x}");
    }
}

#[test]
fn resized_column_stops_at_the_minimum_width() {
    let mut t = TableHarness::new(uniform(50, 20.0), sharing_columns());
    t.press(200.0, 11.0);
    t.move_to(10.0, 11.0);
    t.layout();
    assert_eq!(t.painted_widths(), [100.0, MIN_COL_W, 100.0]);
    // Coming back, the column grows only once the pointer is past the
    // minimum again.
    t.move_to(110.0, 11.0);
    t.layout();
    assert_eq!(t.painted_widths(), [100.0, MIN_COL_W, 100.0]);
    t.move_to(150.0, 11.0);
    t.release(150.0, 11.0);
    t.layout();
    assert_eq!(t.painted_widths(), [100.0, 50.0, 100.0]);
}

#[test]
fn resizing_while_scrolled_sideways() {
    let mut t = TableHarness::new(uniform(50, 20.0), wide_columns());
    t.scroll_right(160.0);
    // Column 0's edge, at 200, shows at 40.
    drag(&mut t, 40.0, 70.0);
    assert_eq!(t.painted_widths(), [230.0, 200.0, 200.0]);
    // Rows are hit at the new widths: content x = 160 + x.
    assert_eq!(t.click_in_body(69.0, 10.0), [(0, 0)]);
    assert_eq!(t.click_in_body(70.0, 10.0), [(0, 1)]);
}

/// Narrowing a column shortens the scroll range. At its end the offset would
/// give way, and take the edge from the pointer with every move of the mouse.
#[test]
fn narrowing_at_the_end_of_the_scroll_range_follows_the_pointer() {
    let mut t = TableHarness::new(uniform(50, 20.0), wide_columns());
    t.scroll_right(1000.0);
    // Column 1 ends at 400 of the content's 600: shown at 100.
    t.press(100.0, 11.0);
    for x in [90.0, 90.0, 90.0, 40.0, 60.0, 60.0] {
        t.move_to(x, 11.0);
        t.layout();
        assert_eq!(t.painted_widths(), [200.0, 100.0 + x, 200.0], "at {x}");
    }
    t.release(60.0, 11.0);
    t.layout();
    assert_eq!(t.painted_widths(), [200.0, 160.0, 200.0]);
    // The released table is scrolled to its new end: column 2 ends at 560.
    t.click(299.0, 11.0);
    assert_eq!(*t.header_clicks.borrow(), [(2, 199.0, 11.0)]);
}

/// The last column's edge never resizes, nor does a column that is not
/// resizable, nor any with the table's `resizable` off.
#[test]
fn edges_that_do_not_resize() {
    let half = vec![TableColumn::exact(100.0).resizable(true); 2];
    let mut t = TableHarness::new(uniform(50, 20.0), half);
    drag(&mut t, 200.0, 230.0);
    assert_eq!(t.painted_widths(), [100.0, 100.0], "last column");

    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    drag(&mut t, 100.0, 130.0);
    assert_eq!(t.painted_widths(), [100.0, 60.0, 140.0], "column says no");

    let mut t =
        TableHarness::configured(uniform(50, 20.0), sharing_columns(), |b| b.resizable(false));
    drag(&mut t, 100.0, 130.0);
    assert_eq!(t.painted_widths(), [100.0; 3], "table says no");
    assert_eq!(*t.overrides.borrow(), [None, None, None]);
}

/// Clearing the shared overrides restores the configured widths.
#[test]
fn clearing_the_overrides_restores_the_widths() {
    let mut t = TableHarness::new(uniform(50, 20.0), sharing_columns());
    drag(&mut t, 100.0, 150.0);
    assert_eq!(t.painted_widths(), [150.0, 100.0, 100.0]);
    t.overrides.borrow_mut().clear();
    t.layout();
    assert_eq!(t.painted_widths(), [100.0; 3]);
}
