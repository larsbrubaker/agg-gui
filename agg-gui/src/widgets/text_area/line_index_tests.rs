//! Tests for the line index without a copy of the text (`line_index.rs`,
//! `line_tree.rs`) and the edit journal it follows (`edit_journal.rs`): after
//! random edits, given by the bytes they changed, the index answers every
//! query as an index built from the new text does, across chunk splits and
//! merges; a chain of journal entries composes into one covering span; a
//! wrap told of an edit by a span that does not fit the text rebuilds and
//! reports every line changed; and an edit in a large buffer touches a chunk's worth of line entries, not
//! every line or row (counted, so the test is deterministic).

use std::sync::Arc;

use super::edit_journal::{cover, EditJournal};
use super::line_index::LineIndex;
use super::line_tree::{entries_touched, BYTES, LINES, ROWS};
use super::text_edit::diff;
use super::wrap_cache::{WrapCache, WrapSource, WrapUpdate};
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::Widget;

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

/// Every query of `index` against the answer for `text` worked out from the
/// text itself.
fn assert_index_is(index: &LineIndex, text: &str, what: &str) {
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(index.line_count(), lines.len(), "{what}: line count");
    assert_eq!(index.text_len(), text.len(), "{what}: bytes");
    assert_eq!(index.row_count(), lines.len(), "{what}: rows (none wrap)");
    let mut start = 0;
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(index.line_start(i), start, "{what}: start of line {i}");
        assert_eq!(index.line(text, i), *line, "{what}: line {i}");
        assert_eq!(index.first_row_of_line(i), i, "{what}: row of line {i}");
        assert_eq!(index.line_of_row(i), i, "{what}: line of row {i}");
        for b in [start, start + line.len()] {
            assert_eq!(index.line_of(b), i, "{what}: line of byte {b}");
        }
        start += line.len() + 1;
    }
    assert_eq!(index.tree().total(LINES), lines.len());
    assert_eq!(index.tree().total(BYTES), text.len());
    assert_eq!(index.tree().total(ROWS), lines.len());
}

/// Random edits to a text of a few thousand short lines (so chunks split
/// and empty out), each applied to the index by the bytes it changed.
#[test]
fn the_index_follows_random_edits_as_a_fresh_index_reads() {
    let mut rng = Lcg(11);
    let mut text: String = (0..3000).map(|i| format!("l{i}\n")).collect();
    let mut index = LineIndex::default();
    index.reset(&text);
    assert_index_is(&index, &text, "built");
    let pieces = ["", "x", "\n", "\n\n\n", "ab\ncd", "é", "日本\n"];
    for step in 0..400 {
        let old = text.clone();
        let a = rng.below(text.len() + 1);
        let a = (0..=a)
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(0);
        // Now and then a cut of hundreds of lines, so a chunk empties.
        let reach = if rng.below(10) == 0 { 4000 } else { 12 };
        let mut b = (a + rng.below(reach)).min(text.len());
        while !text.is_char_boundary(b) {
            b -= 1;
        }
        let piece = if rng.below(20) == 0 {
            "\n".repeat(700)
        } else {
            pieces[rng.below(pieces.len())].to_string()
        };
        text.replace_range(a..b, &piece);
        if let Some(edit) = diff(&old, &text) {
            let span = (
                edit.at,
                edit.at + edit.removed.len(),
                edit.at + edit.inserted.len(),
            );
            assert!(
                index
                    .apply_span(&text, span, &mut |_, _, _| None, &mut |_, _, _| None)
                    .is_some(),
                "step {step}: the span describes the text"
            );
        }
        assert_index_is(&index, &text, &format!("step {step}"));
    }
}

/// A span that does not describe the text (lengths that do not add up)
/// rebuilds the index from the text rather than corrupting it.
#[test]
fn a_span_that_does_not_fit_rebuilds_the_index() {
    let mut index = LineIndex::default();
    index.reset("one\ntwo");
    let text = "one\ntwo\nthree";
    assert!(index
        .apply_span(text, (0, 1, 1), &mut |_, _, _| None, &mut |_, _, _| None)
        .is_none());
    assert_index_is(&index, text, "rebuilt");
}

/// A wrap told of an edit by a span that does not describe the new text
/// indexes the text afresh, and tells the highlighter every line may have
/// changed (it keeps per-line spans the old index located).
#[test]
fn a_wrap_whose_span_does_not_fit_reports_every_line_changed() {
    let font = Arc::new(crate::fonts::standard_ui_font());
    let mut wrap = WrapCache::default();
    let mut journal = EditJournal::default();
    let old = "ab\ncd\nef";
    let first = WrapSource {
        text: old,
        buffer: 1,
        epoch: 0,
        journal: Some(&journal),
    };
    wrap.update(&font, &first, 14.0, 400.0);
    // The text changed in its second line, but the journal claims two bytes
    // were inserted at the start: `ab\nXY` is not whole lines.
    let new = "ab\nXYZ\nef";
    journal.push(0, 1, vec![(0, 0, 2)], Some(""));
    let source = WrapSource {
        text: new,
        buffer: 1,
        epoch: 1,
        journal: Some(&journal),
    };
    let (update, splice) = wrap.update(&font, &source, 14.0, 400.0);
    assert!(matches!(update, WrapUpdate::Rebuilt), "rebuilt");
    let all = line_index::LineSplice {
        first: 0,
        old_end: 3,
        new_end: 3,
    };
    assert_eq!(splice, Some(all), "every line reported");
    assert_index_is(&wrap.index(), new, "rebuilt from the new text");
}

/// The journal's entries compose into one span covering every change, and
/// keep the removed text of a lone edit.
#[test]
fn the_journal_chains_entries_and_covers_their_spans() {
    let mut journal = EditJournal::default();
    journal.push(1, 2, vec![(10, 2, 5)], Some("ab"));
    journal.push(2, 3, Vec::new(), None);
    journal.push(3, 4, vec![(3, 0, 1)], Some(""));
    let one = journal.chain(1, 2).expect("chain 1..2");
    assert_eq!(one.spans, vec![(10, 2, 5)]);
    assert_eq!(one.removed.as_deref(), Some("ab"));
    let caret_only = journal.chain(2, 3).expect("chain 2..3");
    assert!(caret_only.spans.is_empty() && cover(&caret_only.spans).is_none());
    let all = journal.chain(1, 4).expect("chain 1..4");
    assert_eq!(all.spans.len(), 2);
    assert_eq!(all.removed, None, "two edits: no one removed text");
    // Old bytes 3..12 became new bytes 3..16: the insert at 3 moved the
    // first edit's 10..12 (now 15..17 after both) along.
    assert_eq!(cover(&all.spans), Some((3, 12, 16)));
    assert!(journal.chain(4, 1).is_none(), "no way back");
    assert!(
        journal.chain(0, 4).is_none(),
        "nothing from before the first"
    );
}

/// Composing spans matches what the texts say changed.
#[test]
fn covering_spans_spans_the_changed_bytes() {
    let mut rng = Lcg(5);
    for _ in 0..200 {
        let base: String = (0..60).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        let mut text = base.clone();
        let mut spans = Vec::new();
        for _ in 0..1 + rng.below(4) {
            let a = rng.below(text.len() + 1);
            let b = (a + rng.below(6)).min(text.len());
            let piece = "#".repeat(rng.below(4));
            text.replace_range(a..b, &piece);
            spans.push((a, b - a, piece.len()));
        }
        let Some((a, old_end, new_end)) = cover(&spans) else {
            continue;
        };
        assert_eq!(base[..a], text[..a], "the bytes before the cover");
        assert_eq!(
            base[old_end..],
            text[new_end..],
            "the bytes after the cover"
        );
    }
}

fn press(ta: &mut TextArea, key: Key) {
    ta.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
}

/// A keystroke, Enter and Backspace in the middle of a 200,000-line buffer
/// each touch a bounded number of line entries (the edited line's chunk),
/// not the lines or rows below, and leave the rows a fresh wrap makes.
#[test]
fn an_edit_in_a_large_buffer_touches_a_chunk_not_every_line() {
    /// Entries a chunk holds at most, twice (a full one cut in two), and a
    /// few the edit made.
    const BOUND: u64 = 2 * 512 + 8;
    let text: String = (0..200_000)
        .map(|i| format!("row {i} of a file wide enough to wrap at times\n"))
        .collect();
    let font = Arc::new(crate::fonts::standard_ui_font());
    let mut ta = TextArea::new(Arc::clone(&font))
        .with_font_size(14.0)
        .with_text(&text);
    let size = Size::new(260.0, 400.0);
    ta.layout(size);
    let rows = ta.row_count();
    assert!(rows > 200_000, "setup: some lines wrap ({rows} rows)");
    let middle = text.len() / 2;
    ta.move_cursor_to(middle, false);
    ta.layout(size);
    for key in [Key::Char('x'), Key::Enter, Key::Backspace, Key::Backspace] {
        let before = entries_touched();
        press(&mut ta, key.clone());
        ta.layout(size);
        let touched = entries_touched() - before;
        assert!(touched <= BOUND, "{key:?} touched {touched} entries");
    }
    let now = ta.edit.borrow().text.clone();
    let fresh = wrap::wrap_text_indexed(&font, &now, 14.0, ta.wrap_width(ta.wrapped_width));
    // Every line wrapped, as scrolling over the text wraps it.
    ta.wrap_everything();
    let got = ta.cached_lines();
    assert_eq!(got.len(), fresh.len(), "row count");
    for (i, (g, f)) in got.iter().zip(&fresh).enumerate() {
        assert_eq!(
            (g.start, g.end, &g.text),
            (f.start, f.end, &f.text),
            "row {i}"
        );
    }
}
