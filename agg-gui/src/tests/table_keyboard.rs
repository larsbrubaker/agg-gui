//! `Table` with a [`TableKeyboard`]: taking focus, which keys move the
//! current row where, scrolling to it, what the app's callbacks may do, and
//! the outline. That a table without one stays out of the keyboard's way is in
//! `table.rs`; the fixture is `table_fixtures.rs`.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use super::paint_recorder::PathKind;
use super::table_fixtures::*;
use crate::draw_ctx::DrawCtx;
use crate::event::{Key, Modifiers, MouseButton};
use crate::geometry::Size;
use crate::widget::App;
use crate::widgets::rebuilder::Rebuilder;
use crate::widgets::scroll_view::{set_scroll_style, ScrollBarKind, ScrollBarStyle};
use crate::widgets::table::{RowMove, Table, TableBuilder, TableColumn, TableKeyboard, TableRows};
use crate::Color;

/// A table whose app keeps the current row where a key puts it.
struct Keyed {
    t: TableHarness,
    current: Rc<Cell<Option<usize>>>,
    moves: Rc<RefCell<Vec<(usize, bool)>>>,
    /// Keys the table left for the app.
    passed: Rc<Cell<usize>>,
}

impl Keyed {
    /// Focused, with `current` as the current row.
    fn new(rows: TableRows, current: Option<usize>) -> Self {
        Self::with(rows, fitted_columns(), current, |k| k, |b| b)
    }

    fn with(
        rows: TableRows,
        columns: Vec<TableColumn>,
        current: Option<usize>,
        keyboard: impl FnOnce(TableKeyboard) -> TableKeyboard,
        configure: impl FnOnce(TableBuilder) -> TableBuilder,
    ) -> Self {
        let current = Rc::new(Cell::new(current));
        let moves = Rc::new(RefCell::new(Vec::new()));
        let (shown, moved, sink) = (current.clone(), current.clone(), moves.clone());
        let keys = TableKeyboard::new(
            move || shown.get(),
            move |to: RowMove| {
                sink.borrow_mut().push((to.row, to.extend));
                moved.set(Some(to.row));
            },
        );
        let mut t =
            TableHarness::configured(rows, columns, |b| configure(b.keyboard(keyboard(keys))));
        let passed = Rc::new(Cell::new(0));
        let counter = Rc::clone(&passed);
        t.app.set_global_key_handler(move |_, _| {
            counter.set(counter.get() + 1);
            true
        });
        t.app.focus_first();
        Self {
            t,
            current,
            moves,
            passed,
        }
    }

    fn key_with(&mut self, key: Key, modifiers: Modifiers) {
        self.t.app.on_key_down(key, modifiers);
        self.t.layout();
    }

    /// Press `key` from `row` and return the current row after.
    fn from(&mut self, row: impl Into<Option<usize>>, key: Key) -> Option<usize> {
        self.current.set(row.into());
        self.key_with(key, Modifiers::default());
        self.current.get()
    }

    fn focused(&self) -> bool {
        self.t.app.focused_widget_type_name().is_some()
    }

    /// `(left, bottom, right, top)` of the outline's middle, if painted.
    fn outline(&mut self) -> Option<(PathKind, (f64, f64, f64, f64))> {
        let rec = self.t.record();
        let accent = rec.visuals().accent;
        let mut lines = rec
            .strokes
            .iter()
            .filter(|op| op.color == accent && op.kind != PathKind::Freeform);
        let line = lines.next()?;
        assert!(lines.next().is_none(), "one outline");
        Some((line.kind, line.bounds.unwrap()))
    }
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

// ── Focus ───────────────────────────────────────────────────────────────────

#[test]
fn a_press_on_a_row_takes_focus() {
    for sense_click in [true, false] {
        let mut k = Keyed::with(
            uniform(5, 20.0),
            fitted_columns(),
            None,
            |k| k,
            |b| b.sense_click(sense_click),
        );
        k.t.press(50.0, 150.0 + HEADER_H);
        k.t.release(50.0, 150.0 + HEADER_H);
        assert!(!k.focused(), "empty space is not on the rows");
        k.t.press(50.0, 30.0 + HEADER_H);
        assert!(k.focused(), "on the press");
        k.t.release(50.0, 30.0 + HEADER_H);
        assert!(k.focused());
        let clicked: &[_] = if sense_click { &[(1, 0)] } else { &[] };
        assert_eq!(*k.t.clicks.borrow(), clicked, "clicks work as before");
        assert!(k.moves.borrow().is_empty(), "a press moves nothing itself");
    }
}

/// Sorting by a header keeps the rows' focus, but does not take it.
#[test]
fn a_header_press_leaves_focus_as_it_is() {
    let mut k = Keyed::new(uniform(5, 20.0), None);
    assert!(k.focused(), "by Tab or focus_first");
    k.t.click(50.0, 10.0);
    assert!(k.focused());
    k.t.click(50.0, 150.0 + HEADER_H);
    k.t.click(50.0, 10.0);
    assert!(!k.focused());
    assert_eq!(k.t.header_clicks.borrow().len(), 2);
}

/// The table's own scroll bars, thumb and track, leave focus as it is.
#[test]
fn a_scroll_bar_press_leaves_focus_as_it_is() {
    // The bars run along the right and bottom edges, just inside the strip
    // left for a window's resize edge; the thumbs start at the top and left.
    let (right, bottom) = (W - 9.0, HEADER_H + BODY_H - 9.0);
    let bars = [
        ("thumb down", (right, HEADER_H + 12.0)),
        ("track down", (right, HEADER_H + 150.0)),
        ("thumb across", (12.0, bottom)),
        ("track across", (250.0, bottom)),
    ];
    for (name, (x, y)) in bars {
        let mut k = Keyed::with(uniform(50, 20.0), wide_columns(), Some(3), |k| k, |b| b);
        k.t.move_to(x, y);
        k.t.press(x, y);
        assert!(k.focused(), "{name}, pressed");
        k.t.move_to(x - 9.0, y + 9.0);
        k.t.release(x - 9.0, y + 9.0);
        assert!(k.focused(), "{name}, released");
        assert!(k.t.clicks.borrow().is_empty(), "{name} is a bar");
        k.key_with(Key::ArrowDown, Modifiers::default());
        assert_eq!(k.current.get(), Some(4), "{name}: keys still work");

        crate::focus::request_blur();
        k.t.layout();
        k.t.click(x, y);
        assert!(!k.focused(), "{name} does not take focus");
    }
    // Empty space still clears it, also right after a press on a bar.
    let mut k = Keyed::with(uniform(5, 20.0), wide_columns(), Some(3), |k| k, |b| b);
    k.t.click(250.0, bottom);
    assert!(k.focused());
    k.t.click(50.0, HEADER_H + 150.0);
    assert!(!k.focused());
}

#[test]
fn focus_can_be_requested_by_id() {
    let mut k = Keyed::with(
        uniform(5, 20.0),
        fitted_columns(),
        None,
        |k| k.focus_id(77),
        |b| b,
    );
    k.t.click(50.0, 150.0 + HEADER_H);
    assert!(!k.focused());
    crate::focus::request_focus(77);
    k.t.layout();
    assert!(k.focused());
}

// ── Moving ──────────────────────────────────────────────────────────────────

#[test]
fn keys_move_the_current_row() {
    for (rows, page_down, page_up) in [(uniform(100, 20.0), 60, 40), (varying(100), 58, 42)] {
        let mut k = Keyed::new(rows, None);
        assert_eq!(k.from(50, Key::ArrowDown), Some(51));
        assert_eq!(k.from(50, Key::ArrowUp), Some(49));
        assert_eq!(k.from(50, Key::PageDown), Some(page_down));
        assert_eq!(k.from(50, Key::PageUp), Some(page_up));
        assert_eq!(k.from(50, Key::Home), Some(0));
        assert_eq!(k.from(50, Key::End), Some(99));
        assert_eq!(k.moves.borrow().len(), 6);
        assert!(k.moves.borrow().iter().all(|(_, extend)| !extend));
        assert_eq!(k.passed.get(), 0);
    }
}

#[test]
fn shift_asks_to_extend() {
    let mut k = Keyed::new(uniform(100, 20.0), Some(5));
    k.key_with(Key::ArrowDown, shift());
    k.key_with(Key::End, shift());
    k.key_with(Key::ArrowUp, Modifiers::default());
    assert_eq!(*k.moves.borrow(), [(6, true), (99, true), (98, false)]);
}

/// Nothing is reported when the row stays, and the key is still the table's.
#[test]
fn keys_at_the_ends_report_nothing() {
    let mut k = Keyed::new(uniform(100, 20.0), None);
    for key in [Key::ArrowUp, Key::PageUp, Key::Home] {
        assert_eq!(k.from(0, key), Some(0));
    }
    for key in [Key::ArrowDown, Key::PageDown, Key::End] {
        assert_eq!(k.from(99, key), Some(99));
    }
    assert!(k.moves.borrow().is_empty());
    assert_eq!(k.passed.get(), 0);
}

#[test]
fn with_no_current_row_the_table_is_entered_from_either_end() {
    let mut k = Keyed::new(uniform(100, 20.0), None);
    for key in [Key::ArrowDown, Key::PageDown, Key::Home] {
        assert_eq!(k.from(None, key), Some(0));
    }
    for key in [Key::ArrowUp, Key::PageUp, Key::End] {
        assert_eq!(k.from(None, key), Some(99));
    }
    assert_eq!(k.moves.borrow().len(), 6);
}

#[test]
fn a_current_row_past_the_end_moves_from_the_end() {
    let mut k = Keyed::new(uniform(100, 20.0), None);
    assert_eq!(k.from(500, Key::ArrowDown), Some(99));
    assert_eq!(k.from(500, Key::ArrowUp), Some(99));
    assert_eq!(k.from(500, Key::PageUp), Some(90));
    assert_eq!(k.from(usize::MAX, Key::Home), Some(0));
}

#[test]
fn rows_without_height_are_passed_over() {
    let heights = vec![0.0, 20.0, 0.0, 0.0, 20.0, 0.0];
    let mut k = Keyed::new(TableRows::Heterogeneous { heights }, None);
    assert_eq!(k.from(None, Key::ArrowDown), Some(1));
    assert_eq!(k.from(1, Key::ArrowDown), Some(4));
    assert_eq!(k.from(4, Key::ArrowUp), Some(1));
    assert_eq!(k.from(1, Key::End), Some(4));
}

#[test]
fn tables_with_nothing_to_move_over() {
    for rows in [uniform(0, 20.0), uniform(5, 0.0), varying(0)] {
        let mut k = Keyed::with(
            rows,
            fitted_columns(),
            None,
            |k| k.on_activate(|_| ()),
            |b| b,
        );
        for key in [Key::ArrowDown, Key::ArrowUp, Key::PageDown, Key::End] {
            assert_eq!(k.from(None, key), None);
        }
        assert_eq!(k.passed.get(), 0);
        k.key_with(Key::Enter, Modifiers::default());
        assert_eq!(k.passed.get(), 1, "no row to activate");
        assert_eq!(k.outline(), None);
    }
    let mut k = Keyed::with(uniform(9, 20.0), Vec::new(), None, |k| k, |b| b);
    assert_eq!(
        k.from(3, Key::ArrowDown),
        Some(4),
        "rows move without columns"
    );
    assert_eq!(k.outline(), None);
}

/// The keys an app uses itself: disclosure, typing, Escape, any chord.
#[test]
fn other_keys_are_left_to_the_app() {
    let mut k = Keyed::new(uniform(100, 20.0), Some(50));
    let plain = [
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::Escape,
        Key::Delete,
        Key::Enter,
        Key::Char(' '),
        Key::Char('a'),
        Key::F(2),
    ];
    let count = plain.len();
    for key in plain {
        k.key_with(key, Modifiers::default());
    }
    assert_eq!(k.passed.get(), count);
    for chord in 0..3 {
        let modifiers = Modifiers {
            ctrl: chord == 0,
            alt: chord == 1,
            meta: chord == 2,
            shift: false,
        };
        for key in [Key::ArrowDown, Key::Home, Key::PageUp, Key::Enter] {
            k.key_with(key, modifiers);
        }
    }
    assert_eq!(k.passed.get(), count + 12);
    assert_eq!(k.current.get(), Some(50));
    assert!(k.moves.borrow().is_empty());
}

#[test]
fn enter_activates_the_current_row() {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&opened);
    let activate = move |k: TableKeyboard| k.on_activate(move |row| sink.borrow_mut().push(row));
    let mut k = Keyed::with(uniform(9, 20.0), fitted_columns(), None, activate, |b| b);
    k.from(4, Key::Enter);
    assert_eq!(*opened.borrow(), [4]);
    assert_eq!(k.passed.get(), 0);
    k.from(None, Key::Enter);
    k.from(9, Key::Enter);
    assert_eq!(*opened.borrow(), [4], "none, or one that is gone");
    assert_eq!(k.passed.get(), 2);
    assert!(k.moves.borrow().is_empty());
}

// ── Scrolling ───────────────────────────────────────────────────────────────

/// Ten rows of 20 are in view.
#[test]
fn a_move_scrolls_no_further_than_it_must() {
    let mut k = Keyed::new(uniform(50, 20.0), None);
    k.from(8, Key::ArrowDown);
    assert_eq!(k.t.offset.get(), 0.0, "row 9 is whole in view");
    k.from(9, Key::ArrowDown);
    assert_eq!(k.t.offset.get(), 20.0, "row 10 at the bottom");
    k.from(3, Key::ArrowUp);
    assert_eq!(k.t.offset.get(), 20.0);
    k.from(1, Key::ArrowUp);
    assert_eq!(k.t.offset.get(), 0.0, "row 0 at the top");
    k.from(0, Key::PageDown);
    assert_eq!(k.t.offset.get(), 20.0);
    k.from(0, Key::End);
    assert_eq!(k.t.offset.get(), 800.0);
    k.from(49, Key::PageUp);
    assert_eq!(k.t.offset.get(), 780.0);
    // A row partly in view is brought in whole.
    k.t.scroll_to_offset(410.0);
    k.from(21, Key::ArrowUp);
    assert_eq!(k.t.offset.get(), 400.0);
}

/// Row tops: 0, 10, 40, 60, 100, ...
#[test]
fn a_move_scrolls_varying_rows() {
    let mut k = Keyed::new(varying(40), None);
    k.from(7, Key::ArrowDown);
    assert_eq!(k.t.offset.get(), 10.0, "row 8 is 200..210");
    k.from(10, Key::ArrowDown);
    assert_eq!(k.t.offset.get(), 100.0, "row 11 is 260..300");
    k.from(4, Key::ArrowUp);
    assert_eq!(k.t.offset.get(), 60.0, "row 3 is 60..100");
}

#[test]
fn a_row_taller_than_the_view_shows_its_top() {
    let heights = vec![50.0, 500.0, 50.0, 50.0];
    let mut k = Keyed::new(TableRows::Heterogeneous { heights }, None);
    k.from(0, Key::ArrowDown);
    assert_eq!(k.t.offset.get(), 50.0, "from above");
    k.t.scroll_to_offset(450.0);
    k.from(2, Key::ArrowUp);
    assert_eq!(k.t.offset.get(), 50.0, "from below");
}

/// Also when the row does not change, since it may have been scrolled away.
#[test]
fn a_key_at_the_end_brings_the_row_back() {
    let mut k = Keyed::new(uniform(50, 20.0), Some(0));
    k.t.scroll_to_offset(300.0);
    k.from(0, Key::ArrowUp);
    assert_eq!(k.t.offset.get(), 0.0);
    k.t.scroll_to_offset(300.0);
    k.t.layout();
    assert_eq!(k.t.offset.get(), 300.0, "once, not on every layout");
}

/// Row heights that are not whole pixels: the row moved to is painted whole,
/// and nothing scrolls when it already was.
#[test]
fn a_move_shows_fractional_rows_whole() {
    let whole = |t: &mut TableHarness, row: usize| {
        let rec = t.record();
        row_in_window(&rec, row)
            .is_some_and(|(bottom, top)| bottom >= -1e-6 && top <= BODY_H + 1e-6)
    };
    let mut k = Keyed::new(uniform(50, 18.5), None);
    k.t.scroll_to_offset(425.0);
    k.from(22, Key::ArrowUp);
    assert_eq!(k.t.offset.get(), 388.0, "row 21 starts 388.5 down");
    let mut k = Keyed::new(uniform(50, 20.4), None);
    k.from(14, Key::ArrowDown);
    assert_eq!(k.t.offset.get(), 127.0, "row 15 ends 326.4 down");

    let cycled = |heights: [f64; 3]| TableRows::Heterogeneous {
        heights: (0..60).map(|i| heights[i % 3]).collect(),
    };
    for rows in [
        uniform(50, 18.5),
        uniform(51, 18.5),
        uniform(50, 20.4),
        uniform(53, 18.3),
        uniform(57, 19.99),
        cycled([18.3, 0.0, 41.7]),
        cycled([20.25, 198.7, 7.1]),
    ] {
        let last = rows.count() - 1;
        let mut k = Keyed::new(rows.clone(), None);
        for key in [
            Key::Home,
            Key::ArrowDown,
            Key::PageDown,
            Key::ArrowUp,
            Key::PageUp,
            Key::ArrowDown,
            Key::PageDown,
        ] {
            for _ in 0..14 {
                let (from, before) = (k.current.get(), k.t.offset.get());
                let to = k.from(from, key.clone()).unwrap();
                // At either end the scroll view itself can stop up to half a
                // pixel short, and no offset shows the first or last row whole.
                if to == 0 || to == last {
                    continue;
                }
                assert!(whole(&mut k.t, to), "{key:?} to {to} of {rows:?}");
                let after = k.t.offset.get();
                k.t.scroll_to_offset(before);
                if whole(&mut k.t, to) {
                    assert_eq!(after, before, "{key:?} to {to}: was in view");
                }
                k.t.scroll_to_offset(after);
            }
        }
    }
}

/// A row can fit the view with less than a pixel to spare, and no whole-pixel
/// offset then shows all of it: its top is what counts.
#[test]
fn a_row_that_barely_fits_shows_its_top() {
    let heights = vec![20.25, 199.8, 7.1, 20.25, 199.8, 7.1];
    let mut k = Keyed::new(TableRows::Heterogeneous { heights }, None);
    for (from, key) in [(0, Key::ArrowDown), (2, Key::ArrowUp)] {
        k.from(from, key);
        let rec = k.t.record();
        let (bottom, top) = row_in_window(&rec, 1).unwrap();
        assert!(top <= BODY_H + 1e-6 && bottom > -1.0, "{bottom}..{top}");
    }
}

/// A solid horizontal bar covers the bottom of the area; the row stops above.
#[test]
fn a_solid_scroll_bar_takes_its_room() {
    const BAR: f64 = 15.0;
    set_scroll_style(ScrollBarStyle {
        bar_width: BAR,
        floating_width: BAR,
        outer_margin: 0.0,
        inner_margin: 0.0,
        kind: ScrollBarKind::Solid,
        edge_guard: 0.0,
        ..ScrollBarStyle::default()
    });
    let mut k = Keyed::with(uniform(50, 20.0), wide_columns(), None, |k| k, |b| b);
    k.from(8, Key::ArrowDown);
    assert_eq!(k.t.offset.get(), BAR, "row 9 ends 200 down");
    k.from(0, Key::End);
    assert_eq!(k.t.offset.get(), 800.0 + BAR);
}

/// Several keys between two frames, as with a fast key repeat.
#[test]
fn keys_between_layouts_add_up() {
    let mut k = Keyed::new(uniform(1_000_000, 20.0), Some(0));
    for _ in 0..3 {
        k.t.app.on_key_down(Key::PageDown, Modifiers::default());
    }
    k.t.layout();
    assert_eq!(k.current.get(), Some(30));
    assert_eq!(k.t.offset.get(), 420.0);
    k.from(30, Key::End);
    assert_eq!(k.current.get(), Some(999_999));
    assert_eq!(k.t.painted_rows(3).last(), Some(&999_999));
}

// ── What the callbacks may do ───────────────────────────────────────────────

/// A key may change the rows and the next one come before a layout.
#[test]
fn a_key_moves_over_the_rows_there_are_now() {
    let count = Rc::new(Cell::new(5));
    let source = Rc::clone(&count);
    let mut k = Keyed::with(
        uniform(5, 20.0),
        fitted_columns(),
        Some(4),
        |k| k,
        |b| b.rows_provider(Box::new(move || uniform(source.get(), 20.0))),
    );
    count.set(50);
    k.t.app.on_key_down(Key::ArrowDown, Modifiers::default());
    assert_eq!(k.current.get(), Some(5), "past the old last row");
    count.set(3);
    k.t.app.on_key_down(Key::End, Modifiers::default());
    assert_eq!(k.current.get(), Some(2), "the new last row");
}

#[test]
fn the_app_can_ask_for_the_current_row_to_be_shown() {
    let reveal = Rc::new(Cell::new(false));
    let (asked, offset) = (Rc::clone(&reveal), Rc::new(Cell::new(0.0)));
    let shared = Rc::clone(&offset);
    let mut k = Keyed::with(
        uniform(100, 20.0),
        fitted_columns(),
        Some(50),
        |k| k.reveal_cell(asked),
        |b| b.scroll_offset_cell(shared),
    );
    k.t.layout();
    assert_eq!(offset.get(), 0.0, "not until it is asked");
    reveal.set(true);
    k.t.layout();
    assert!(!reveal.get(), "asked once");
    assert_eq!(offset.get(), 51.0 * 20.0 - BODY_H, "at the bottom");
    k.current.set(Some(49));
    reveal.set(true);
    k.t.layout();
    assert_eq!(offset.get(), 51.0 * 20.0 - BODY_H, "it is in view already");
    k.current.set(Some(10));
    reveal.set(true);
    k.t.layout();
    assert_eq!(offset.get(), 200.0, "at the top");
    k.current.set(None);
    reveal.set(true);
    k.t.layout();
    assert!(!reveal.get(), "without a current row too");
    assert_eq!(offset.get(), 200.0);
}

/// `on_move` changes everything the table shares with the app.
#[test]
fn on_move_may_change_the_table() {
    let rows = Rc::new(RefCell::new(uniform(50, 20.0)));
    let selection = Rc::new(RefCell::new(HashSet::new()));
    let scroll_to = Rc::new(Cell::new(None));
    let offset = Rc::new(Cell::new(0.0));
    let current = Rc::new(Cell::new(Some(0)));
    let keys = {
        let (rows, selection, scroll_to) = (rows.clone(), selection.clone(), scroll_to.clone());
        let (shown, moved) = (current.clone(), current.clone());
        let live = rows.clone();
        let activated = rows.clone();
        TableKeyboard::new(
            move || shown.get().filter(|row| *row < live.borrow().count()),
            move |to| {
                *rows.borrow_mut() = varying(30);
                selection.borrow_mut().insert(to.row);
                scroll_to.set(Some(to.row));
                moved.set(Some(to.row));
                crate::focus::request_focus(5);
            },
        )
        .on_activate(move |_| *activated.borrow_mut() = uniform(2, 20.0))
        .focus_id(5)
    };
    let mut t = TableHarness::configured(uniform(0, 20.0), fitted_columns(), |b| {
        b.rows_cell(rows.clone())
            .selection(selection.clone())
            .scroll_to_row_cell(scroll_to.clone())
            .scroll_offset_cell(offset.clone())
            .keyboard(keys)
    });
    t.app.focus_first();
    let mut key = |key| {
        t.app.on_key_down(key, Modifiers::default());
        t.layout();
        t.paint().iter().filter(|c| c.selected).count()
    };
    assert_eq!(key(Key::ArrowDown), 3, "one row of three cells");
    assert_eq!(current.get(), Some(1));
    // `scroll_to_row` puts the row at the top, where it is in view already.
    assert_eq!(offset.get(), 10.0);
    key(Key::End);
    assert_eq!(current.get(), Some(29));
    key(Key::Enter);
    assert_eq!(rows.borrow().count(), 2);
    key(Key::ArrowUp);
    assert_eq!(current.get(), Some(1), "no current row: from the end");
}

/// An app may build the table anew for each current row. What the old one had
/// still to scroll must not be lost with it.
#[test]
fn a_table_rebuilt_by_each_move_still_scrolls() {
    let current = Rc::new(Cell::new(Some(9)));
    let offset = Rc::new(Cell::new(0.0));
    let (version, shown, shared) = (current.clone(), current.clone(), offset.clone());
    let list = Rebuilder::new(
        move || version.get().map_or(0, |row| row as u64 + 1),
        move || {
            let (shown, moved) = (shown.clone(), shown.clone());
            let keys = TableKeyboard::new(move || shown.get(), move |to| moved.set(Some(to.row)));
            let table = Table::builder()
                .columns(fitted_columns())
                .header_height(HEADER_H)
                .rows(uniform(50, 20.0))
                .scroll_offset_cell(shared.clone())
                .keyboard(keys)
                .build(font());
            Box::new(table)
        },
    );
    let mut app = App::new(Box::new(list));
    let size = Size::new(W, HEADER_H + BODY_H);
    app.layout(size);
    app.focus_first();
    for (key, times, row, at) in [
        (Key::ArrowDown, 5, 14, 100.0),
        (Key::PageDown, 1, 24, 300.0),
        (Key::Home, 1, 0, 0.0),
    ] {
        for _ in 0..times {
            app.on_key_down(key.clone(), Modifiers::default());
            app.layout(size);
        }
        assert_eq!(current.get(), Some(row));
        assert_eq!(offset.get(), at, "row {row} in view");
    }
}

/// The rows may be in another order by the time they are laid out: the table
/// scrolls to where the current row is then.
#[test]
fn the_row_is_found_again_after_a_reorder() {
    let current = Rc::new(Cell::new(Some(0)));
    let (shown, moved) = (current.clone(), current.clone());
    let keys = TableKeyboard::new(
        move || shown.get(),
        // The row moved to is sorted down to 40.
        move |_| moved.set(Some(40)),
    );
    let mut t = TableHarness::configured(uniform(50, 20.0), fitted_columns(), |b| b.keyboard(keys));
    t.app.focus_first();
    t.app.on_key_down(Key::ArrowDown, Modifiers::default());
    t.layout();
    assert_eq!(t.offset.get(), 41.0 * 20.0 - BODY_H);
}

/// The app may turn a move down.
#[test]
fn a_move_the_app_refuses_leaves_the_row() {
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    let keys = TableKeyboard::new(|| Some(3), move |_| count.set(count.get() + 1));
    let mut t = TableHarness::configured(uniform(50, 20.0), fitted_columns(), |b| b.keyboard(keys));
    t.app.focus_first();
    for _ in 0..2 {
        t.app.on_key_down(Key::End, Modifiers::default());
        t.layout();
    }
    assert_eq!(asked.get(), 2);
    assert_eq!(t.offset.get(), 0.0);
}

// ── Outline ─────────────────────────────────────────────────────────────────

/// A one pixel line inside the row's edges, only while the table has focus.
#[test]
fn the_current_row_is_outlined_while_focused() {
    let mut k = Keyed::new(uniform(50, 20.0), Some(2));
    // Row 2 is 40..60 down, so 140..160 up.
    let row_2 = (PathKind::Rect, (0.5, 140.5, W - 0.5, 159.5));
    assert_eq!(k.outline(), Some(row_2));
    k.from(2, Key::ArrowDown);
    let row_3 = (PathKind::Rect, (0.5, 120.5, W - 0.5, 139.5));
    assert_eq!(k.outline(), Some(row_3));
    k.current.set(None);
    assert_eq!(k.outline(), None, "no current row");
    k.current.set(Some(30));
    assert_eq!(k.outline(), None, "out of view");
    k.current.set(Some(500));
    assert_eq!(k.outline(), None, "gone");

    k.current.set(Some(2));
    crate::focus::request_blur();
    k.t.layout();
    assert_eq!(k.outline(), None, "without focus");
    k.t.click(50.0, HEADER_H + 5.0);
    assert_eq!(k.outline(), Some(row_2), "focused by a press");
}

#[test]
fn the_outline_follows_row_bands() {
    let bands = [Color::rgb(1.0, 0.5, 0.0), Color::rgb(0.0, 0.5, 1.0)];
    for (radius, kind) in [(6.0, PathKind::RoundedRect), (0.0, PathKind::Rect)] {
        let mut k = Keyed::with(
            varying(8),
            fitted_columns(),
            Some(1),
            |k| k,
            |b| b.row_bands(bands, radius, false),
        );
        assert_eq!(k.outline(), Some((kind, (0.5, 160.5, W - 0.5, 189.5))));
    }
}

/// A table without a keyboard draws no outline, clicked or not.
#[test]
fn no_outline_without_a_keyboard() {
    let mut t = TableHarness::new(uniform(50, 20.0), fitted_columns());
    t.click_in_body(50.0, 10.0);
    let rec = t.record();
    assert_eq!(rec.strokes_with(rec.visuals().accent), 0);
}

#[test]
fn right_presses_focus_too() {
    let mut k = Keyed::new(uniform(5, 20.0), None);
    k.t.click(50.0, 150.0 + HEADER_H);
    let (x, y) = (50.0, 30.0 + HEADER_H);
    k.t.app
        .on_mouse_down(x, y, MouseButton::Right, Modifiers::default());
    assert!(k.focused(), "a context menu's keys go to the row");
}
