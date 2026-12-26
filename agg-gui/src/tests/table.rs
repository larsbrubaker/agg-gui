//! `Table` characterization tests for its rows: which ones the cell painter
//! is called for and with what rect, what a click reports, hover, and that
//! the table stays out of keyboard handling.
//!
//! They pin what apps see, for uniform and varying row heights, so the code
//! underneath can change. Where the answer is odd, the test records it and
//! says so. Scrolling to a row, the header and column resizing
//! are in `table_scroll_columns.rs`; timings in `table_perf.rs`.

use std::cell::Cell;
use std::rc::Rc;

use super::table_fixtures::*;
use crate::event::{Event, EventResult, Key, Modifiers, MouseButton};
use crate::geometry::Rect;
use crate::widget::Widget;
use crate::widgets::table::TableRows;

fn rows(range: std::ops::RangeInclusive<usize>) -> Vec<usize> {
    range.collect()
}

// ── Painting ────────────────────────────────────────────────────────────────

/// Rows starting exactly at the viewport's bottom edge are painted too (the
/// loop runs half a pixel past it), so an aligned view paints one row more
/// than shows: 11 rows of 20 px in 200 px. Odd, but recorded as is.
#[test]
fn uniform_rows_painted_at_each_offset() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    assert_eq!(t.painted_rows(3), rows(0..=10), "top");
    t.scroll_to_offset(30.0);
    assert_eq!(t.painted_rows(3), rows(1..=11), "mid-row");
    t.scroll_to_offset(31.0);
    assert_eq!(t.painted_rows(3), rows(1..=11), "past mid-row");
    t.scroll_to_offset(39.0);
    assert_eq!(t.painted_rows(3), rows(1..=11), "last pixel of row 1");
    t.scroll_to_offset(40.0);
    assert_eq!(t.painted_rows(3), rows(2..=12), "exact row edge");
    t.scroll_to_offset(800.0);
    assert_eq!(t.painted_rows(3), rows(40..=49), "end");
}

/// Row tops: 0, 10, 40, 60, 100, 110, 140, 160, 200, ...
#[test]
fn varying_rows_painted_at_each_offset() {
    let mut t = TableHarness::new(varying(40), fitted_columns());
    assert_eq!(t.painted_rows(3), rows(0..=8), "top");
    t.scroll_to_offset(50.0);
    assert_eq!(t.painted_rows(3), rows(2..=10), "mid-row");
    t.scroll_to_offset(59.0);
    assert_eq!(t.painted_rows(3), rows(2..=10), "last pixel of row 2");
    t.scroll_to_offset(60.0);
    assert_eq!(t.painted_rows(3), rows(3..=11), "exact row edge");
    t.scroll_to_offset(800.0);
    assert_eq!(t.painted_rows(3), rows(32..=39), "end");
}

/// `CellInfo::rect` is in the body's own space: Y-up from the bottom of the
/// whole content, whatever the scroll offset.
#[test]
fn uniform_cell_rects() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    for offset in [0.0, 30.0, 40.0, 800.0] {
        t.scroll_to_offset(offset);
        for cell in t.paint() {
            let (x, w) = [(0.0, 100.0), (100.0, 60.0), (160.0, 140.0)][cell.col];
            let y = 1000.0 - (cell.row + 1) as f64 * 20.0;
            assert_eq!(cell.rect, Rect::new(x, y, w, 20.0), "{cell:?}");
        }
    }
}

#[test]
fn varying_cell_rects() {
    let mut t = TableHarness::new(varying(40), fitted_columns());
    for offset in [0.0, 50.0, 60.0, 800.0] {
        t.scroll_to_offset(offset);
        for cell in t.paint() {
            let (x, w) = [(0.0, 100.0), (100.0, 60.0), (160.0, 140.0)][cell.col];
            let (top, h) = [(0.0, 10.0), (10.0, 30.0), (40.0, 20.0), (60.0, 40.0)][cell.row % 4];
            let top = (cell.row / 4) as f64 * 100.0 + top;
            assert_eq!(cell.rect, Rect::new(x, 1000.0 - top - h, w, h), "{cell:?}");
        }
    }
}

/// Where the cells land in the window (Y-up), scrolled both ways.
#[test]
fn cells_land_in_the_window_at_the_scrolled_place() {
    let mut t = TableHarness::new(uniform(50, 20.0), wide_columns());
    t.scroll_to_offset(30.0);
    t.scroll_right(80.0);
    let rec = t.record();
    let at = |name: &str| {
        let (_, pos, _) = rec.text_clips.iter().find(|(s, ..)| s == name).unwrap();
        *pos
    };
    // Row 1 is 20..40 of the content, so its bottom is 10 px below the top.
    assert_eq!(at("r1c0"), (-80.0, BODY_H - 10.0));
    assert_eq!(at("r3c1"), (120.0, BODY_H - 50.0));
    assert_eq!(at("H0"), (-80.0, BODY_H));
    assert_eq!(at("H1"), (120.0, BODY_H), "header follows the columns");
}

/// Columns outside the window are painted: only rows are virtualised.
#[test]
fn every_column_of_a_visible_row_is_painted() {
    let mut t = TableHarness::new(uniform(3, 20.0), wide_columns());
    assert_eq!(t.painted_rows(3), rows(0..=2));
}

#[test]
fn a_million_uniform_rows_paint_only_the_visible_ones() {
    let mut t = TableHarness::new(uniform(1_000_000, 20.0), fitted_columns());
    assert_eq!(t.painted_rows(3), rows(0..=10));
    t.scroll_to_offset(10_000_010.0);
    assert_eq!(t.painted_rows(3), rows(500_000..=500_010));
    t.scroll_to_offset(20_000_000.0 - BODY_H);
    assert_eq!(t.painted_rows(3), rows(999_990..=999_999));
    assert_eq!(
        t.paint().last().unwrap().rect,
        Rect::new(160.0, 0.0, 140.0, 20.0)
    );
}

/// The row set is read live: heights changed through the shared cell show in
/// the next frame, also when the row count stays the same.
#[test]
fn changed_heights_are_picked_up_by_the_next_layout() {
    let mut t = TableHarness::new(varying(40), fitted_columns());
    t.paint();
    if let TableRows::Heterogeneous { heights } = &mut *t.rows.borrow_mut() {
        heights[0] = 110.0;
    }
    t.layout();
    assert_eq!(t.painted_rows(3), rows(0..=4));
    assert_eq!(t.paint()[0].rect, Rect::new(0.0, 990.0, 100.0, 110.0));
    assert_eq!(t.click_in_body(5.0, 105.0), [(0, 0)]);

    *t.rows.borrow_mut() = uniform(2, 50.0);
    t.layout();
    assert_eq!(t.painted_rows(3), rows(0..=1));
}

/// Even with no layout in between, hit testing already uses the new heights
/// (the content height, and so the scroll range, waits for the layout).
#[test]
fn changed_heights_are_hit_tested_before_the_next_layout() {
    let mut t = TableHarness::new(varying(40), fitted_columns());
    if let TableRows::Heterogeneous { heights } = &mut *t.rows.borrow_mut() {
        heights[0] = 110.0;
    }
    assert_eq!(t.click_in_body(5.0, 105.0), [(0, 0)]);
}

#[test]
fn rows_provider_is_asked_on_every_layout() {
    let count = Rc::new(Cell::new(2));
    let source = Rc::clone(&count);
    let mut t = TableHarness::configured(uniform(0, 20.0), fitted_columns(), |b| {
        b.rows_provider(Box::new(move || uniform(source.get(), 20.0)))
    });
    assert_eq!(t.painted_rows(3), rows(0..=1));
    count.set(4);
    t.layout();
    assert_eq!(t.painted_rows(3), rows(0..=3));
}

// ── Clicks ──────────────────────────────────────────────────────────────────

#[test]
fn click_reports_row_and_column() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    assert_eq!(t.click_in_body(50.0, 10.0), [(0, 0)]);
    assert_eq!(t.click_in_body(130.0, 50.0), [(2, 1)]);
    assert_eq!(t.click_in_body(200.0, 190.0), [(9, 2)]);
    // A column boundary belongs to the column on its right.
    assert_eq!(t.click_in_body(99.0, 10.0), [(0, 0)]);
    assert_eq!(t.click_in_body(100.0, 10.0), [(0, 1)]);
    assert_eq!(t.click_in_body(160.0, 10.0), [(0, 2)]);

    let mut t = TableHarness::new(varying(40), fitted_columns());
    assert_eq!(t.click_in_body(50.0, 5.0), [(0, 0)]);
    assert_eq!(t.click_in_body(130.0, 35.0), [(1, 1)]);
    assert_eq!(t.click_in_body(200.0, 95.0), [(3, 2)]);
}

#[test]
fn click_while_scrolled_both_ways() {
    let mut t = TableHarness::new(uniform(50, 20.0), wide_columns());
    t.scroll_to_offset(410.0);
    t.scroll_right(160.0);
    // Content x = 160 + x, content y = 410 + y.
    assert_eq!(t.click_in_body(20.0, 5.0), [(20, 0)]);
    assert_eq!(t.click_in_body(39.0, 15.0), [(21, 0)]);
    assert_eq!(t.click_in_body(40.0, 15.0), [(21, 1)]);
    assert_eq!(t.click_in_body(250.0, 100.0), [(25, 2)]);

    let mut t = TableHarness::new(varying(40), wide_columns());
    t.scroll_to_offset(450.0);
    t.scroll_right(160.0);
    // Row 18 covers 440..460, row 19 460..500, row 20 500..510.
    assert_eq!(t.click_in_body(20.0, 5.0), [(18, 0)]);
    assert_eq!(t.click_in_body(40.0, 15.0), [(19, 1)]);
    assert_eq!(t.click_in_body(250.0, 55.0), [(20, 2)]);
}

/// A click exactly on the line between two rows goes to the row below, whose
/// pixel is painted there, as a column boundary goes to the column after it.
/// (Changed on purpose with `agg_gui::grid`: it went to the row above.)
#[test]
fn click_on_a_row_edge_goes_to_the_row_below() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    assert_eq!(t.click_in_body(50.0, 0.0), [(0, 0)]);
    assert_eq!(t.click_in_body(50.0, 19.0), [(0, 0)]);
    assert_eq!(t.click_in_body(50.0, 20.0), [(1, 0)]);
    assert_eq!(t.click_in_body(50.0, 40.0), [(2, 0)]);
    // Scrolled exactly to row 5, the body's first line is row 5's.
    t.scroll_to_offset(100.0);
    assert_eq!(t.click_in_body(50.0, 0.0), [(5, 0)]);
    assert_eq!(t.click_in_body(50.0, 20.0), [(6, 0)]);

    let mut t = TableHarness::new(varying(40), fitted_columns());
    assert_eq!(t.click_in_body(50.0, 10.0), [(1, 0)]);
    assert_eq!(t.click_in_body(50.0, 40.0), [(2, 0)]);
    assert_eq!(t.click_in_body(50.0, 60.0), [(3, 0)]);
}

#[test]
fn click_below_the_last_row_reports_nothing() {
    for spec in [
        uniform(2, 25.0),
        TableRows::Heterogeneous {
            heights: vec![10.0, 40.0],
        },
    ] {
        let mut t = TableHarness::new(spec, fitted_columns());
        assert_eq!(t.click_in_body(50.0, 49.0), [(1, 0)]);
        // The last row's bottom edge is already outside. (Changed on purpose
        // with `agg_gui::grid`: it counted as the last row.)
        assert_eq!(t.click_in_body(50.0, 50.0), []);
        assert_eq!(t.click_in_body(50.0, 51.0), []);
        assert_eq!(t.click_in_body(50.0, 150.0), []);
    }
}

/// From the last column's right edge on nothing is reported. (Changed on
/// purpose with `agg_gui::grid`: exactly on the edge it was column 0.)
#[test]
fn click_right_of_the_last_column() {
    for spec in [uniform(5, 20.0), varying(4)] {
        let mut t = TableHarness::new(
            spec,
            fitted_columns().into_iter().take(2).collect(), // 160 px wide
        );
        assert_eq!(t.click_in_body(159.0, 5.0), [(0, 1)]);
        assert_eq!(t.click_in_body(160.0, 5.0), []);
        assert_eq!(t.click_in_body(161.0, 5.0), []);
        assert_eq!(t.click_in_body(250.0, 5.0), []);
    }
}

/// A click is the release alone: the row under the release is reported,
/// wherever the press was.
#[test]
fn click_is_reported_for_the_row_under_the_release() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    t.press(50.0, HEADER_H + 10.0);
    assert!(t.clicks.borrow().is_empty(), "nothing on the press");
    t.release(130.0, HEADER_H + 70.0);
    assert_eq!(*t.clicks.borrow(), [(3, 1)]);
}

#[test]
fn only_the_left_button_clicks() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    let y = HEADER_H + 10.0;
    for button in [MouseButton::Right, MouseButton::Middle] {
        t.app.on_mouse_down(50.0, y, button, Modifiers::default());
        t.app.on_mouse_up(50.0, y, button, Modifiers::default());
    }
    assert!(t.clicks.borrow().is_empty());
}

#[test]
fn nothing_is_reported_with_sense_click_off() {
    for spec in [uniform(50, 20.0), varying(40)] {
        let mut t = TableHarness::configured(spec, fitted_columns(), |b| b.sense_click(false));
        assert_eq!(t.click_in_body(50.0, 10.0), []);
        assert_eq!(t.click_in_body(130.0, 50.0), []);
    }
}

// ── Hover ───────────────────────────────────────────────────────────────────

/// Tracked with `sense_click` off as well.
#[test]
fn hover_follows_the_pointer() {
    for sense in [true, false] {
        let mut t = TableHarness::configured(uniform(50, 20.0), fitted_columns(), |b| {
            b.sense_click(sense)
        });
        assert_eq!(t.hovered_row(), None);
        t.move_in_body(50.0, 10.0);
        assert_eq!(t.hovered_row(), Some(0));
        t.move_in_body(200.0, 50.0);
        assert_eq!(t.hovered_row(), Some(2));
        // As for a click, the line between two rows is the row below's.
        // (Changed on purpose with `agg_gui::grid`: it was the row above's.)
        t.move_in_body(200.0, 40.0);
        assert_eq!(t.hovered_row(), Some(2));
        t.move_in_body(200.0, 39.0);
        assert_eq!(t.hovered_row(), Some(1));
        t.scroll_to_offset(410.0);
        t.move_in_body(200.0, 5.0);
        assert_eq!(t.hovered_row(), Some(20));

        let mut t =
            TableHarness::configured(varying(40), fitted_columns(), |b| b.sense_click(sense));
        t.move_in_body(50.0, 35.0);
        assert_eq!(t.hovered_row(), Some(1));
        t.scroll_to_offset(450.0);
        t.move_in_body(50.0, 15.0);
        assert_eq!(t.hovered_row(), Some(19));
    }
}

#[test]
fn hover_ends_when_the_pointer_leaves_the_rows() {
    for spec in [
        uniform(3, 20.0),
        TableRows::Heterogeneous {
            heights: vec![20.0, 10.0, 30.0],
        },
    ] {
        let two_columns = fitted_columns().into_iter().take(2).collect(); // 160 px wide
        let mut t = TableHarness::new(spec, two_columns);
        let onto_row = |t: &mut TableHarness| {
            t.move_in_body(50.0, 10.0);
            assert_eq!(t.hovered_row(), Some(0));
        };
        onto_row(&mut t);
        t.move_to(50.0, 10.0);
        assert_eq!(t.hovered_row(), None, "onto the header");
        onto_row(&mut t);
        t.move_in_body(50.0, 100.0);
        assert_eq!(t.hovered_row(), None, "below the last row");
        onto_row(&mut t);
        t.move_in_body(200.0, 10.0);
        assert_eq!(t.hovered_row(), None, "right of the last column");
        onto_row(&mut t);
        t.app.on_mouse_leave();
        assert_eq!(t.hovered_row(), None, "out of the window");
    }
}

/// Rows scrolled under a still pointer keep the hover on the old row until
/// the pointer moves.
#[test]
fn hover_stays_on_its_row_when_the_rows_scroll() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    t.move_in_body(50.0, 110.0);
    assert_eq!(t.hovered_row(), Some(5));
    t.scroll_to_offset(40.0);
    assert_eq!(t.hovered_row(), Some(5));
    t.move_in_body(50.0, 111.0);
    assert_eq!(t.hovered_row(), Some(7));
}

// ── Empty and degenerate tables ─────────────────────────────────────────────

/// Paint, click, hover, scroll-to and drag; what they reported.
fn exercise(t: &mut TableHarness) -> Vec<(usize, usize)> {
    t.paint();
    t.move_in_body(50.0, 0.5);
    t.move_in_body(50.0, 50.0);
    t.scroll_to.set(Some(3));
    t.layout();
    t.paint();
    assert_eq!(t.scroll_to.get(), None);
    t.click(50.0, 10.0);
    t.click_in_body(50.0, 50.0)
}

#[test]
fn no_rows() {
    for spec in [uniform(0, 20.0), varying(0), uniform(0, 0.0)] {
        let mut t = TableHarness::new(spec, fitted_columns());
        assert!(exercise(&mut t).is_empty());
        assert!(t.paint().is_empty());
        assert_eq!(t.offset.get(), 0.0);
        assert_eq!(t.hovered_row(), None);
    }
}

/// Rows without a height are never painted, whichever way they are given.
/// (Changed on purpose with `agg_gui::grid`: uniform ones were all painted,
/// so a million of them were a million painter calls.)
#[test]
fn only_zero_height_rows() {
    for spec in [
        uniform(1_000_000, 0.0),
        TableRows::Heterogeneous {
            heights: vec![0.0; 5],
        },
    ] {
        let mut t = TableHarness::new(spec, fitted_columns());
        assert!(exercise(&mut t).is_empty());
        assert!(t.paint().is_empty());
        assert_eq!(t.click_in_body(50.0, 0.0), []);
    }
}

/// Zero-height rows between others: neither painted nor clicked. (Changed on
/// purpose with `agg_gui::grid`: those after a sized row were painted, with
/// empty rects, and one leading the list took a click on its edge.)
#[test]
fn zero_height_rows_between_others() {
    let heights = vec![0.0, 20.0, 0.0, 0.0, 20.0];
    let mut t = TableHarness::new(TableRows::Heterogeneous { heights }, fitted_columns());
    assert_eq!(t.painted_rows(3), [1, 4]);
    assert_eq!(t.click_in_body(50.0, 0.0), [(1, 0)]);
    assert_eq!(t.click_in_body(50.0, 19.0), [(1, 0)]);
    assert_eq!(t.click_in_body(50.0, 20.0), [(4, 0)]);
}

/// Without columns nothing is painted and there is nothing to click. (Changed
/// on purpose with `agg_gui::grid`: clicks were reported, as column 0.)
#[test]
fn no_columns() {
    for spec in [uniform(50, 20.0), varying(40)] {
        let mut t = TableHarness::new(spec, Vec::new());
        t.scroll_to.set(Some(4));
        t.layout();
        assert!(t.paint().is_empty());
        t.move_in_body(50.0, 5.0);
        assert_eq!(t.click_in_body(250.0, 5.0), []);
        t.click(50.0, 10.0);
        assert!(t.header_clicks.borrow().is_empty());
    }
}

// ── Keyboard ────────────────────────────────────────────────────────────────

fn any_focusable(widget: &dyn Widget) -> bool {
    widget.is_focusable() || widget.children().iter().any(|c| any_focusable(c.as_ref()))
}

fn keys() -> [Key; 10] {
    [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::PageUp,
        Key::PageDown,
        Key::Home,
        Key::End,
        Key::Enter,
        Key::Char(' '),
    ]
}

#[test]
fn table_takes_no_focus() {
    let mut t = TableHarness::new(uniform(50, 20.0), wide_columns());
    assert!(!any_focusable(t.app.root()));
    t.click_in_body(50.0, 50.0);
    assert_eq!(t.app.focused_widget_type_name(), None, "by a click");
    t.app.on_key_down(Key::Tab, Modifiers::default());
    assert_eq!(t.app.focused_widget_type_name(), None, "by Tab");
    t.app.focus_first();
    assert_eq!(t.app.focused_widget_type_name(), None, "by focus_first");
}

/// Every key passes on to the app's own handler and leaves the table as it
/// was, also when handed to the table directly.
#[test]
fn table_ignores_keys() {
    let mut t = TableHarness::new(uniform(50, 20.0), wide_columns());
    let passed = Rc::new(Cell::new(0));
    let counter = Rc::clone(&passed);
    t.app.set_global_key_handler(move |_, _| {
        counter.set(counter.get() + 1);
        false
    });
    t.scroll_to_offset(200.0);
    t.click_in_body(50.0, 50.0);
    let before = t.paint();
    for key in keys() {
        t.app.on_key_down(key.clone(), Modifiers::default());
        t.app.on_key_up(key.clone(), Modifiers::default());
        let modifiers = Modifiers::default();
        let table = t.app.root_mut();
        let down = Event::KeyDown {
            key: key.clone(),
            modifiers,
        };
        let up = Event::KeyUp { key, modifiers };
        assert_eq!(table.on_event(&down), EventResult::Ignored);
        assert_eq!(table.on_event(&up), EventResult::Ignored);
    }
    t.layout();
    assert_eq!(passed.get(), keys().len(), "the app hears every key");
    assert_eq!(t.offset.get(), 200.0);
    assert_eq!(t.paint(), before, "no sideways scroll either");
    assert!(t.clicks.borrow().is_empty());
}
