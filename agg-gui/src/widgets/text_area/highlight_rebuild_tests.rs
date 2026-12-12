//! Widget-level tests of the stateful highlighter across a rebuild and far
//! from the top: an area rebuilt on the same [`TextAreaHistory`] takes over the
//! highlighting of the one before it (`layout_park.rs`) unless its highlighter
//! differs, rows at the bottom of a long file are coloured as highlighting it
//! from the top colours them, and a frameless area (as Notewell's editor, on
//! the over-scan band and its strips like a framed one) recolours the rows
//! below an edit.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use super::highlight_cache_tests::{block_comment_spans, BlockComments, COMMENT};
use super::scroll_watch_tests::source_line_rows;
use super::*;
use crate::color::Color;
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::widget::paint_subtree;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

fn doc(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the text"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn layout_and_paint(ta: &mut TextArea, fb: &mut Framebuffer) {
    ta.layout(Size::new(fb.width() as f64, fb.height() as f64));
    let mut ctx = GfxCtx::new(fb);
    paint_subtree(ta, &mut ctx);
}

fn on_history(history: &TextAreaHistory, calls: &Rc<Cell<u64>>) -> TextArea {
    TextArea::new(font())
        .with_font_size(13.0)
        .with_history(history.clone())
        .with_stateful_highlighter(BlockComments(Rc::clone(calls)))
}

/// The spans every source line of `text` gets, highlighted from the top.
fn reference_spans(text: &str) -> Vec<Vec<(usize, usize, Color)>> {
    let mut state = false;
    text.split('\n')
        .map(|line| {
            let (spans, out) = block_comment_spans(line, state);
            state = out;
            spans
        })
        .collect()
}

/// Every painted row's spans, as the area has them, against the reference
/// cut to that row (rows are whole source lines here: nothing wraps).
fn assert_painted_rows_match(ta: &TextArea, text: &str) {
    let reference = reference_spans(text);
    let top = (ta.vbar.offset / ta.cached_line_h).floor() as usize;
    let shown = (ta.inner_height() / ta.cached_line_h).ceil() as usize;
    let lines = ta.cached_lines();
    let last = (top + shown).min(lines.len() - 1);
    let rows = lines[top..=last].iter().zip(&reference[top..=last]);
    for (row, (line, expected)) in (top..).zip(rows) {
        assert_eq!(
            ta.row_spans(&line.as_row()),
            Some(expected.clone()),
            "row {row} ({:?})",
            line.text
        );
    }
}

#[test]
fn a_rebuild_scrolled_to_the_end_does_not_highlight_from_the_top_again() {
    let calls = Rc::new(Cell::new(0));
    let history = TextArea::new(font()).with_text(doc(100_000)).history();
    let mut fb = Framebuffer::new(400, 300);
    let mut first = on_history(&history, &calls);
    layout_and_paint(&mut first, &mut fb);
    let end = first.max_scroll_y();
    first.set_scroll_offset(end);
    layout_and_paint(&mut first, &mut fb);
    assert!(
        calls.get() >= 100_000,
        "setup: scrolling to the end highlights every line above it"
    );
    drop(first);

    calls.set(0);
    let mut rebuilt = on_history(&history, &calls);
    layout_and_paint(&mut rebuilt, &mut fb);
    assert_eq!(rebuilt.scroll_offset(), end, "setup: back at the end");
    assert!(
        calls.get() < 100,
        "a rebuild of the same text highlights again only what changed: {} calls",
        calls.get()
    );
    let text = rebuilt.text();
    assert_painted_rows_match(&rebuilt, &text);
}

#[test]
fn a_rebuild_after_an_edit_highlights_the_edit_and_colours_follow_it() {
    let calls = Rc::new(Cell::new(0));
    let history = TextArea::new(font()).with_text(doc(2_000)).history();
    let mut fb = Framebuffer::new(400, 300);
    let mut first = on_history(&history, &calls);
    layout_and_paint(&mut first, &mut fb);
    drop(first);
    // An edit through the buffer while no area is shown opens a comment.
    {
        let edit = history.edit_state();
        let mut st = edit.borrow_mut();
        st.text.insert_str(0, "/*");
        st.note_text_change();
    }
    let mut rebuilt = on_history(&history, &calls);
    layout_and_paint(&mut rebuilt, &mut fb);
    let text = rebuilt.text();
    assert_painted_rows_match(&rebuilt, &text);
    assert_eq!(
        rebuilt.row_spans(&rebuilt.cached_lines()[3].clone().as_row()),
        Some(vec![(0, rebuilt.cached_lines()[3].text.len(), COMMENT)]),
        "the rows below the opener are comment"
    );
}

/// A highlighter painting every line one colour, at a given revision.
struct Plain(Color, u64);

impl StatefulHighlighter for Plain {
    type State = ();
    fn highlight_line(&self, line: &str, _: &()) -> (Vec<HighlightSpan>, ()) {
        (vec![(0, line.len(), self.0)], ())
    }
    fn revision(&self) -> u64 {
        self.1
    }
}

#[test]
fn a_rebuild_with_another_highlighter_does_not_take_over_its_colours() {
    const RED: Color = Color::rgb(0.9, 0.1, 0.1);
    const BLUE: Color = Color::rgb(0.1, 0.1, 0.9);
    let history = TextArea::new(font()).with_text(doc(50)).history();
    let mut fb = Framebuffer::new(400, 300);
    let build = |color, revision| {
        TextArea::new(font())
            .with_history(history.clone())
            .with_stateful_highlighter(Plain(color, revision))
    };
    let mut red = build(RED, 0);
    layout_and_paint(&mut red, &mut fb);
    drop(red);
    // Same type, another revision: a different highlighting.
    let mut blue = build(BLUE, 1);
    layout_and_paint(&mut blue, &mut fb);
    let row = blue.cached_lines()[0].clone();
    assert_eq!(
        blue.row_spans(&row.as_row()),
        Some(vec![(0, row.text.len(), BLUE)])
    );
    drop(blue);
    // Another type altogether.
    let calls = Rc::new(Cell::new(0));
    let mut comments = on_history(&history, &calls);
    layout_and_paint(&mut comments, &mut fb);
    assert_eq!(comments.row_spans(&row.as_row()), Some(vec![]));
}

#[test]
fn rows_at_the_bottom_of_a_long_file_are_coloured_as_from_the_top() {
    let calls = Rc::new(Cell::new(0));
    // A comment opened on the first line closes near the end.
    let mut lines: Vec<String> = doc(10_000).split('\n').map(str::to_string).collect();
    lines[0].insert_str(0, "/*");
    lines[9_990].push_str(" */ after");
    let text = lines.join("\n");
    let mut ta = TextArea::new(font())
        .with_font_size(13.0)
        .with_text(text.clone())
        .with_stateful_highlighter(BlockComments(Rc::clone(&calls)));
    let mut fb = Framebuffer::new(400, 300);
    layout_and_paint(&mut ta, &mut fb);
    let end = ta.max_scroll_y();
    ta.set_scroll_offset(end);
    layout_and_paint(&mut ta, &mut fb);
    assert_painted_rows_match(&ta, &text);
    let inside = ta.cached_lines()[9_985].clone();
    assert!(
        ta.row_spans(&inside.as_row()).is_some(),
        "row 9985 is painted"
    );
}

/// Count of pixels differing between two framebuffers.
fn differing(a: &Framebuffer, b: &Framebuffer) -> usize {
    a.pixels()
        .chunks_exact(4)
        .zip(b.pixels().chunks_exact(4))
        .filter(|(x, y)| x != y)
        .count()
}

#[test]
fn a_frameless_area_recolours_the_rows_below_an_edit() {
    let calls = Rc::new(Cell::new(0));
    let frameless = |text: String| {
        TextArea::new(font())
            .with_font_size(13.0)
            .with_frame(false)
            .with_text(text)
            .with_stateful_highlighter(BlockComments(Rc::clone(&calls)))
    };
    let (w, h) = (400, 300);
    let mut ta = frameless(doc(200));
    layout_and_paint(&mut ta, &mut Framebuffer::new(w, h));
    assert!(ta.band.active, "setup: a frameless area bands");
    ta.set_cursor_to_start();
    ta.insert_str("/*");
    let mut edited = Framebuffer::new(w, h);
    layout_and_paint(&mut ta, &mut edited);
    let text = ta.text();
    assert_painted_rows_match(&ta, &text);

    let mut fresh = frameless(text);
    {
        let mut st = fresh.edit.borrow_mut();
        st.cursor = 2;
        st.anchor = 2;
    }
    let mut reference = Framebuffer::new(w, h);
    layout_and_paint(&mut fresh, &mut reference);
    assert_eq!(
        differing(&edited, &reference),
        0,
        "the edited area paints as a fresh one of the edited text"
    );
}

/// A rebuilt area that takes over the parked rows of the one before it
/// (`layout_park.rs`) with the text unchanged wraps nothing, yet its scroll
/// watch is new: a gutter beside it (Notewell's) reads the row of each source
/// line from it, so it must be published at the first wrap all the same.
#[test]
fn a_rebuild_publishes_the_row_map_to_its_new_scroll_watch() {
    let font = font();
    let history = TextArea::new(Arc::clone(&font))
        .with_text(doc(50))
        .history();
    let build = |watch: &Rc<RefCell<TextAreaScrollInfo>>| {
        TextArea::new(Arc::clone(&font))
            .with_font_size(13.0)
            .with_history(history.clone())
            .with_scroll_watch(Rc::clone(watch))
    };
    let mut fb = Framebuffer::new(400, 300);
    let first_watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let mut first = build(&first_watch);
    layout_and_paint(&mut first, &mut fb);
    let rows: Vec<usize> = (0..50).collect();
    assert_eq!(source_line_rows(&first_watch.borrow()), rows, "setup");
    drop(first);

    let watch = Rc::new(RefCell::new(TextAreaScrollInfo::default()));
    let mut rebuilt = build(&watch);
    layout_and_paint(&mut rebuilt, &mut fb);
    assert_eq!(source_line_rows(&watch.borrow()), rows);
}

/// Parked layouts are kept for the few histories parked most recently
/// (`layout_park.rs`), not for every document an app ever showed, and a
/// history's layout goes when the history does.
#[test]
fn only_the_most_recently_parked_layouts_are_kept() {
    use super::layout_park::{is_parked, parked_count, PARKED_HISTORIES};
    let font = font();
    let mut histories: Vec<TextAreaHistory> = (0..PARKED_HISTORIES + 1)
        .map(|i| {
            TextArea::new(Arc::clone(&font))
                .with_text(doc(20 + i))
                .history()
        })
        .collect();
    let mut fb = Framebuffer::new(200, 100);
    for history in &histories {
        let mut area = TextArea::new(Arc::clone(&font)).with_history(history.clone());
        layout_and_paint(&mut area, &mut fb);
    }
    assert!(
        !is_parked(&histories[0]),
        "the least recently parked is evicted"
    );
    assert!(histories[1..].iter().all(is_parked));
    assert_eq!(parked_count(), PARKED_HISTORIES);

    // Showing an evicted document again parks it as the most recent.
    let mut area = TextArea::new(Arc::clone(&font)).with_history(histories[0].clone());
    layout_and_paint(&mut area, &mut fb);
    drop(area);
    assert!(is_parked(&histories[0]) && !is_parked(&histories[1]));

    let last = histories.pop().expect("histories");
    drop(last);
    assert_eq!(
        parked_count(),
        PARKED_HISTORIES - 1,
        "a dropped history's layout goes"
    );
}
