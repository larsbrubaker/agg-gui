//! Tests of the per-keystroke and per-frame line lookups of a [`TextArea`]:
//! the caret's row (`geometry.rs`, `line_for_cursor`), the scroll watch's
//! source-line-to-row map after an edit (`scroll.rs`), and the line count and
//! caret line and column a [`TextAreaHistory`] answers (`line_query.rs`).
//!
//! Each is checked against the plain scan it replaces, after random edits,
//! and counted: an idle frame must not read the text, and a keystroke within
//! a line must not rewrite the row map of a large file.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::line_query::scan_count;
use super::line_tree::entries_touched;
use super::scroll_watch_tests::source_line_rows;
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::Widget;

const SIZE: Size = Size::new(160.0, 300.0);

fn font() -> Arc<Font> {
    Arc::new(crate::fonts::standard_ui_font())
}

/// A small deterministic generator (64-bit LCG), so failures replay.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
}

/// Short and long lines, empty lines, and multi-byte text, so a 160 px area
/// soft-wraps some of them.
fn sample_text() -> String {
    let mut s = String::new();
    for i in 0..40 {
        match i % 5 {
            0 => s.push_str(""),
            1 => s.push_str("short"),
            2 => s.push_str("a much longer line that wraps across several rows here"),
            3 => s.push_str("çé🙂 naïve multi-byte"),
            _ => s.push_str(&format!("line {i}")),
        }
        s.push('\n');
    }
    s.push_str("last");
    s
}

fn watched_area(text: String, watch: &Rc<RefCell<TextAreaScrollInfo>>) -> TextArea {
    let mut ta = TextArea::new(font())
        .with_font_size(13.0)
        .with_text(text)
        .with_scroll_watch(Rc::clone(watch));
    ta.set_bounds(Rect::new(0.0, 0.0, SIZE.width, SIZE.height));
    ta.layout(SIZE);
    ta.on_event(&Event::FocusGained);
    ta
}

fn key(ta: &mut TextArea, key: Key) {
    ta.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
}

/// The first row of every source line, found by walking the current rows:
/// what the watch's row queries must answer.
fn rebuilt_row_map(ta: &TextArea) -> Vec<usize> {
    let mut rows = vec![0];
    for (i, row) in ta.cached_lines().iter().enumerate() {
        if row.hard_break {
            rows.push(i + 1);
        }
    }
    rows
}

/// The caret's row by the linear scan `line_for_cursor` used to run.
fn scanned_row(ta: &TextArea, byte_pos: usize) -> usize {
    ta.cached_lines()
        .iter()
        .position(|l| byte_pos >= l.start && byte_pos <= l.end)
        .unwrap_or(ta.cached_lines().len().saturating_sub(1))
}

/// The caret's 0-based line and char column by scanning the text.
fn scanned_line_col(text: &str, cursor: usize) -> (usize, usize) {
    let mut at = cursor.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let before = &text[..at];
    let start = before.rfind('\n').map_or(0, |p| p + 1);
    (
        before.matches('\n').count(),
        before[start..].chars().count(),
    )
}

/// Move the caret to a random char boundary and make a random edit: type,
/// Enter, Backspace (joining lines at a line start), Delete, or paste text
/// with newlines over a selection.
fn random_edit(ta: &mut TextArea, rng: &mut Lcg) {
    let len = ta.edit.borrow().text.len();
    let mut at = rng.below(len + 1);
    {
        let st = ta.edit.borrow();
        while !st.text.is_char_boundary(at) {
            at -= 1;
        }
    }
    ta.move_cursor_to(at, false);
    match rng.below(6) {
        0 => key(ta, Key::Char('x')),
        1 => key(ta, Key::Enter),
        2 => key(ta, Key::Backspace),
        3 => key(ta, Key::Delete),
        4 => ta.insert_str("pasted\ntwo lines and a long one that wraps\n"),
        _ => {
            let len = ta.edit.borrow().text.len();
            let mut end = (at + rng.below(80)).min(len);
            while !ta.edit.borrow().text.is_char_boundary(end) {
                end -= 1;
            }
            ta.set_selection(at, end);
            ta.insert_str("y\nz");
        }
    }
}

#[test]
fn the_caret_row_is_the_row_a_scan_finds() {
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let ta = watched_area(sample_text(), &watch);
    assert!(ta.cached_lines().len() > 45, "the sample must soft-wrap");
    let len = ta.edit.borrow().text.len();
    for pos in 0..=len + 2 {
        assert_eq!(ta.line_for_cursor(pos), scanned_row(&ta, pos), "byte {pos}");
    }
    let empty = TextArea::new(font());
    assert_eq!(empty.line_for_cursor(0), 0);
}

#[test]
fn the_row_map_follows_edits_as_a_rebuild_would() {
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let mut ta = watched_area(sample_text(), &watch);
    let mut rng = Lcg(7);
    for step in 0..300 {
        random_edit(&mut ta, &mut rng);
        ta.layout(SIZE);
        assert_eq!(
            source_line_rows(&watch.borrow()),
            rebuilt_row_map(&ta),
            "step {step}"
        );
    }
}

/// The row queries read the line index, so an edit writes no map; what it
/// writes in the index is the touched line's entry and the rest of its chunk
/// (`line_tree.rs`), whatever the file's size. Enter, which adds a line and
/// a row and moves every one below, writes no more than that either.
#[test]
fn typing_within_a_line_of_a_large_file_rewrites_no_row_map_entry() {
    /// A chunk holds at most this many lines (`line_tree.rs`); an edit
    /// rewrites at most a chunk's entries and the few lines it made, or two
    /// chunks when a full one is cut.
    const BOUND: u64 = 2 * 512 + 8;
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let text: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
    let mut ta = watched_area(text, &watch);
    let middle = ta.edit.borrow().text.len() / 2;
    ta.move_cursor_to(middle, false);
    ta.layout(SIZE);
    let before = entries_touched();
    key(&mut ta, Key::Char('x'));
    ta.layout(SIZE);
    let touched = entries_touched() - before;
    assert!(
        touched <= BOUND,
        "a keystroke touched {touched} line entries"
    );
    assert_eq!(source_line_rows(&watch.borrow()), rebuilt_row_map(&ta));
    // Enter adds a row: the lines below the caret move, by their sums alone.
    let (caret_line, _) = ta.history().caret_line_col();
    let before = entries_touched();
    key(&mut ta, Key::Enter);
    ta.layout(SIZE);
    let touched = entries_touched() - before;
    assert!(
        touched <= BOUND,
        "{touched} entries touched for Enter on line {caret_line} of 20,001"
    );
    assert_eq!(source_line_rows(&watch.borrow()), rebuilt_row_map(&ta));
}

#[test]
fn line_count_and_caret_follow_edits_and_caret_moves() {
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let mut ta = watched_area(sample_text(), &watch);
    let history = ta.history();
    let mut rng = Lcg(11);
    for step in 0..200 {
        random_edit(&mut ta, &mut rng);
        if step % 3 != 0 {
            ta.layout(SIZE);
        }
        let (text, cursor) = {
            let st = ta.edit.borrow();
            (st.text.clone(), st.cursor)
        };
        assert_eq!(
            history.line_count(),
            text.split('\n').count(),
            "step {step}"
        );
        assert_eq!(
            history.caret_line_col(),
            scanned_line_col(&text, cursor),
            "step {step}"
        );
    }
}

#[test]
fn an_idle_frame_and_a_caret_move_do_not_scan_the_text() {
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let mut ta = watched_area(sample_text(), &watch);
    let history = ta.history();
    let before = scan_count();
    for _ in 0..3 {
        let _ = (history.line_count(), history.caret_line_col());
    }
    ta.move_cursor_to(200, false);
    let _ = history.caret_line_col();
    key(&mut ta, Key::Char('q'));
    ta.layout(SIZE);
    let _ = (history.line_count(), history.caret_line_col());
    assert_eq!(scan_count(), before, "a query read the text");
}

#[test]
fn a_write_from_outside_before_the_next_layout_is_answered_right() {
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let ta = watched_area(sample_text(), &watch);
    let history = ta.history();
    let _ = history.line_count();
    {
        let state = ta.edit_state();
        let mut st = state.borrow_mut();
        st.text = "one\ntwo\nthree".to_owned();
        st.cursor = st.text.len();
        st.anchor = st.cursor;
        st.note_text_change();
    }
    // The area has not wrapped the new text: its index is of the old one.
    assert_eq!(history.line_count(), 3);
    assert_eq!(history.caret_line_col(), (2, 5));
}

#[test]
fn a_history_without_an_area_counts_chars_not_bytes() {
    let state = Rc::new(RefCell::new(TextEditState::default()));
    let history = TextAreaHistory::new(Rc::clone(&state));
    assert_eq!(history.line_count(), 1);
    assert_eq!(history.caret_line_col(), (0, 0));
    {
        let mut st = state.borrow_mut();
        st.text = "ab\nçé🙂x".to_owned();
        st.cursor = "ab\nçé🙂".len();
        st.note_text_change();
    }
    assert_eq!(history.line_count(), 2);
    assert_eq!(history.caret_line_col(), (1, 3));
    // A caret inside a character counts as at its start.
    state.borrow_mut().cursor = "ab\nç".len() + 1;
    assert_eq!(history.caret_line_col(), (1, 1));
}

#[test]
fn a_rebuilt_area_on_the_same_history_answers_from_its_own_index() {
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let first = watched_area(sample_text(), &watch);
    let history = first.history();
    drop(first);
    let mut second = TextArea::new(font())
        .with_font_size(15.0)
        .with_history(history.clone());
    second.set_bounds(Rect::new(0.0, 0.0, SIZE.width, SIZE.height));
    second.layout(SIZE);
    second.on_event(&Event::FocusGained);
    second.move_cursor_to(10, false);
    key(&mut second, Key::Enter);
    second.layout(SIZE);
    let before = scan_count();
    let text = second.edit.borrow().text.clone();
    assert_eq!(history.line_count(), text.split('\n').count());
    assert_eq!(history.caret_line_col(), scanned_line_col(&text, 11));
    assert_eq!(scan_count(), before);
}

#[test]
fn the_rows_near_the_clip_hold_every_row_paint_would_draw() {
    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let mut ta = watched_area(sample_text(), &watch);
    let h = ta.cached_line_h;
    for offset in [0.0, 3.5, h * 7.25, ta.max_scroll_y()] {
        ta.set_scroll_offset(offset);
        for (lo, hi) in [
            (0.0, SIZE.height),
            (-200.0, 40.0),
            (250.0, 900.0),
            (-1e4, -9e3),
        ] {
            let near = ta.rows_near_clip(lo, hi);
            for i in 0..ta.cached_lines().len() {
                let top = ta.line_top_y(i);
                let drawn = !(top < lo || top - h > hi);
                assert!(
                    !drawn || near.contains(&i),
                    "row {i} at offset {offset} in clip {lo}..{hi} is outside {near:?}"
                );
            }
            assert!(near.len() <= ((hi - lo) / h) as usize + 6, "{near:?}");
        }
    }
}
