//! Widget-level tests for [`TextArea`]'s stateful highlighter
//! (`stateful_highlight.rs`): a large text is highlighted only down to the
//! last painted row, a keystroke that keeps the state highlights one line, a
//! typed `/*` repaints every row it recolours (the dirty strip reaches past the
//! edited line, and a strip raster equals a full one pixel for pixel), the
//! cached spans are cut to wrapped rows, a revision bump recolours, and the
//! per-row closure of `with_highlighter` behaves as before. The cache itself is
//! tested in `highlight_cache_tests.rs`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use super::band_tests::stable_window;
use super::highlight_cache_tests::{BlockComments, COMMENT};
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

/// Insert `s` at byte `at` the way the edit funnels do (advance the epoch,
/// collapse the caret after it).
fn insert(ta: &mut TextArea, at: usize, s: &str) {
    let mut st = ta.edit.borrow_mut();
    st.text.insert_str(at, s);
    st.cursor = at + s.len();
    st.anchor = st.cursor;
    st.epoch = st.epoch.wrapping_add(1);
    drop(st);
    ta.mark_dirty();
}

fn remove(ta: &mut TextArea, at: usize, len: usize) {
    let mut st = ta.edit.borrow_mut();
    st.text.replace_range(at..at + len, "");
    st.cursor = at;
    st.anchor = at;
    st.epoch = st.epoch.wrapping_add(1);
    drop(st);
    ta.mark_dirty();
}

/// Whether wrapped row `row` paints wholly in the comment colour.
fn row_is_comment(ta: &TextArea, row: usize) -> bool {
    let line = &ta.cached_lines()[row];
    ta.row_spans(&line.as_row()) == Some(vec![(0, line.text.len(), COMMENT)])
}

fn area(text: String, calls: &Rc<Cell<u64>>) -> TextArea {
    TextArea::new(font())
        .with_font_size(13.0)
        .with_text(text)
        .with_stateful_highlighter(BlockComments(Rc::clone(calls)))
}

#[test]
fn opening_a_large_text_highlights_only_the_painted_rows() {
    let calls = Rc::new(Cell::new(0));
    let mut ta = area(doc(100_000), &calls);
    let mut fb = Framebuffer::new(400, 300);
    layout_and_paint(&mut ta, &mut fb);
    let rows_shown = (300.0 / ta.cached_line_h).ceil() as u64;
    assert!(calls.get() >= rows_shown, "every shown row is highlighted");
    assert!(
        calls.get() <= rows_shown * 2 + 16,
        "only the shown rows, the band's over-scan and a margin are highlighted, \
         not the 100k lines: {} calls for {rows_shown} shown rows",
        calls.get()
    );
}

#[test]
fn a_keystroke_that_keeps_the_state_highlights_one_line() {
    let calls = Rc::new(Cell::new(0));
    let mut ta = area(doc(10_000), &calls);
    let mut fb = Framebuffer::new(400, 300);
    layout_and_paint(&mut ta, &mut fb);
    calls.set(0);
    insert(&mut ta, 2, "x");
    layout_and_paint(&mut ta, &mut fb);
    assert_eq!(calls.get(), 1, "one line re-highlighted for one keystroke");
}

#[test]
fn typing_an_opener_recolours_the_rows_below_and_deleting_it_restores_them() {
    let calls = Rc::new(Cell::new(0));
    let mut ta = area(doc(200), &calls);
    let mut fb = Framebuffer::new(400, 300);
    layout_and_paint(&mut ta, &mut fb);
    assert!(!row_is_comment(&ta, 5));

    insert(&mut ta, 0, "/*");
    layout_and_paint(&mut ta, &mut fb);
    assert!(
        row_is_comment(&ta, 1) && row_is_comment(&ta, 5),
        "rows below are comment"
    );

    remove(&mut ta, 0, 2);
    layout_and_paint(&mut ta, &mut fb);
    assert!(
        !row_is_comment(&ta, 1) && !row_is_comment(&ta, 5),
        "and plain again"
    );
}

#[test]
fn the_dirty_strip_covers_every_recoloured_row() {
    let calls = Rc::new(Cell::new(0));
    let mut ta = area(doc(200), &calls);
    let mut fb = Framebuffer::new(400, 300);
    layout_and_paint(&mut ta, &mut fb);
    assert!(ta.band.active, "the band must be active for a strip edit");
    insert(&mut ta, 0, "/*");
    ta.layout(Size::new(400.0, 300.0));
    let (first, last) = ta.render_dirty_lines.get().expect("a strip is planned");
    let shown = (300.0 / ta.cached_line_h) as usize;
    assert_eq!(first, 0);
    assert!(
        last >= shown,
        "the strip reaches every recoloured row on screen, not just the edited one: \
         rows {first}..={last}, {shown} shown"
    );
}

#[test]
fn a_strip_repaint_after_an_opener_equals_a_full_raster() {
    // `stable_window` (band_tests.rs) retries when a parallel test flips the
    // theme mid-measurement, which forces a full raster.
    let (strips, differing) = stable_window(|| {
        let (w, h) = (400u32, 300u32);
        let calls = Rc::new(Cell::new(0));
        let mut a = area(doc(200), &calls);
        layout_and_paint(&mut a, &mut Framebuffer::new(w, h));
        insert(&mut a, 0, "/*");
        let mut fb_a = Framebuffer::new(w, h);
        layout_and_paint(&mut a, &mut fb_a);

        let mut b = area(format!("/*{}", doc(200)), &calls);
        {
            let mut st = b.edit.borrow_mut();
            st.cursor = 2;
            st.anchor = 2;
        }
        let mut fb_b = Framebuffer::new(w, h);
        layout_and_paint(&mut b, &mut fb_b);
        // The whole frame, padding and corners included: a strip that
        // reaches the band bottom repaints whole rows over cleared ones
        // (`strip_edge_tests.rs`).
        let differing = fb_a
            .pixels()
            .chunks(4)
            .zip(fb_b.pixels().chunks(4))
            .filter(|(x, y)| x != y)
            .count();
        (a.debug_strip_raster_count(), differing)
    });
    assert_eq!(strips, 1, "the edit took the strip path");
    assert_eq!(
        differing, 0,
        "{differing} px differ between strip and full rasters"
    );
}

#[test]
fn a_wrapped_comment_line_is_coloured_on_every_row() {
    let calls = Rc::new(Cell::new(0));
    let long = format!("/* {} */\nafter", "word ".repeat(60));
    let mut ta = area(long, &calls);
    let mut fb = Framebuffer::new(200, 300);
    layout_and_paint(&mut ta, &mut fb);
    let rows = ta.cached_lines().len() - 1;
    assert!(rows > 2, "the comment wraps over several rows");
    for row in 0..rows {
        assert!(row_is_comment(&ta, row), "row {row} is comment");
    }
    assert_eq!(
        ta.row_spans(&ta.cached_lines()[rows].clone().as_row()),
        Some(vec![])
    );
}

/// A highlighter colouring every line in a colour set from outside, bumping
/// its revision when the colour changes.
struct Tinted(Rc<Cell<(u64, Color)>>);

impl StatefulHighlighter for Tinted {
    type State = ();
    fn highlight_line(&self, line: &str, _: &()) -> (Vec<HighlightSpan>, ()) {
        (vec![(0, line.len(), self.0.get().1)], ())
    }
    fn revision(&self) -> u64 {
        self.0.get().0
    }
}

#[test]
fn a_revision_bump_recolours_without_a_text_change() {
    const RED: Color = Color::rgb(0.9, 0.1, 0.1);
    const BLUE: Color = Color::rgb(0.1, 0.1, 0.9);
    let tint = Rc::new(Cell::new((0, RED)));
    let mut ta = TextArea::new(font())
        .with_text("some text")
        .with_stateful_highlighter(Tinted(Rc::clone(&tint)));
    let mut fb = Framebuffer::new(200, 100);
    layout_and_paint(&mut ta, &mut fb);
    let line = ta.cached_lines()[0].clone();
    assert_eq!(ta.row_spans(&line.as_row()), Some(vec![(0, 9, RED)]));
    let sig = ta.cache_sig();
    tint.set((1, BLUE));
    layout_and_paint(&mut ta, &mut fb);
    assert_eq!(ta.row_spans(&line.as_row()), Some(vec![(0, 9, BLUE)]));
    assert!(
        ta.cache_sig() != sig,
        "the revision is in the cache signature"
    );
}

#[test]
fn the_closure_highlighter_still_sees_each_wrapped_row() {
    let seen = Rc::new(RefCell::new(Vec::<String>::new()));
    let log = Rc::clone(&seen);
    let mut ta = TextArea::new(font())
        .with_text(format!("{}\nshort", "word ".repeat(40)))
        .with_highlighter(move |row| {
            log.borrow_mut().push(row.to_string());
            vec![]
        });
    let mut fb = Framebuffer::new(200, 300);
    layout_and_paint(&mut ta, &mut fb);
    let rows: Vec<String> = ta.cached_lines().iter().map(|r| r.text.clone()).collect();
    let seen = seen.borrow();
    for row in rows.iter().filter(|r| !r.is_empty()) {
        assert!(seen.contains(row), "the closure is handed the row {row:?}");
    }
    assert!(rows.len() > 2, "the first line wraps");
}

#[test]
fn installing_one_highlighter_replaces_the_other() {
    let calls = Rc::new(Cell::new(0));
    let ta = TextArea::new(font())
        .with_highlighter(|_| vec![])
        .with_stateful_highlighter(BlockComments(Rc::clone(&calls)));
    assert!(ta.highlighter.is_none() && ta.stateful.is_some());
    let ta = ta.with_highlighter(|_| vec![]);
    assert!(ta.highlighter.is_some() && ta.stateful.is_none());
}

/// Scrolled to the end of a large text, the area's highlighter keeps spans
/// for the painted lines only and a state every few dozen lines, not every
/// line's spans; scrolled back to the top, the lines there are coloured as
/// highlighting from scratch colours them.
#[test]
fn the_end_of_a_large_text_keeps_spans_for_the_painted_lines_only() {
    let calls = Rc::new(Cell::new(0));
    let text = format!("/* open\n{}\nclose */ after", doc(50_000));
    let mut ta = area(text, &calls);
    let mut fb = Framebuffer::new(400, 300);
    layout_and_paint(&mut ta, &mut fb);
    ta.set_scroll_offset(ta.content_height());
    layout_and_paint(&mut ta, &mut fb);
    let (kept, checkpoints) = ta.stateful.as_ref().map_or((0, 0), |e| e.kept());
    let rows_shown = (300.0 / ta.cached_line_h).ceil() as usize;
    assert!(
        kept <= rows_shown * 3 + 16,
        "{kept} lines keep spans for {rows_shown} shown rows"
    );
    assert!(checkpoints <= 50_000 / 64 + 4, "{checkpoints} checkpoints");
    let last = ta.row_count() - 1;
    assert!(!row_is_comment(&ta, last), "after the closer: plain");
    assert!(row_is_comment(&ta, last - 3), "inside the comment");
    ta.set_scroll_offset(0.0);
    layout_and_paint(&mut ta, &mut fb);
    assert!(row_is_comment(&ta, 2), "inside the comment at the top");
}
