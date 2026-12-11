//! Strip-repaint tests for a [`TextArea`] with a stateful highlighter
//! (`stateful_highlight.rs`), framed and frameless, on the over-scan band
//! with LCD text (the strip path). Typing `/*` recolours every row below the
//! edited one without changing their text, so the strip must reach them
//! (`band.rs`, `plan_dirty_strip`): when the opener arrives in one key or two,
//! with a `layout` after each key or only after the last, and with another
//! edit landing between the `layout` that planned a strip and its `paint`.
//!
//! Every case compares the whole frame, pixel for pixel, with a fresh area
//! holding the same text, caret, frame and highlighter painted once (a full
//! raster), and counts the strip repaints, so a strip silently turned into a
//! full repaint fails as well as one that misses a row.

use std::cell::Cell;
use std::rc::Rc;

use super::band_tests::{font, stable_window, tall_doc};
use super::edit_strip_tests::{assert_same_pixels, key, line_start, paint_unlaid, set_caret, H, W};
use super::frameless_band_tests::with_lcd;
use super::highlight_cache_tests::BlockComments;
use super::*;
use crate::event::Key;
use crate::widget::Widget;

/// An area of `text` at 13 px, framed or not, with the block-comment
/// highlighter.
fn commented(frame: bool, text: &str) -> TextArea {
    TextArea::new(font())
        .with_font_size(13.0)
        .with_frame(frame)
        .with_text(text)
        .with_stateful_highlighter(BlockComments(Rc::new(Cell::new(0))))
}

/// [`commented`] holding [`tall_doc`], laid out and painted with the caret on
/// line 3, so the band is active and its buffer retained.
fn primed(frame: bool) -> TextArea {
    let mut ta = commented(frame, &tall_doc());
    ta.layout(Size::new(W, H));
    set_caret(&ta, line_start(3) + 2);
    show(&mut ta);
    show(&mut ta);
    assert!(ta.band.active, "frame {frame}: the band is active");
    ta
}

fn show(ta: &mut TextArea) -> Vec<u8> {
    ta.layout(Size::new(W, H));
    paint_unlaid(ta, W)
}

/// The pixels of a fresh [`commented`] area with `a`'s text, caret and
/// frame, painted once.
fn fresh(a: &TextArea) -> Vec<u8> {
    let st = a.edit.borrow().clone();
    let mut b = commented(a.frame, &st.text);
    b.layout(Size::new(W, H));
    set_caret(&b, st.cursor);
    let pixels = show(&mut b);
    assert_eq!(
        b.vbar.offset, a.vbar.offset,
        "the reference is not scrolled"
    );
    pixels
}

/// On a [`primed`] area, run `steps` and paint once at the end with no
/// layout first (the framework's dirty mark, as after an event). Returns the
/// strip repaints the steps and that paint ran, its pixels and the fresh
/// reference.
fn run(frame: bool, steps: impl Fn(&mut TextArea)) -> (u64, Vec<u8>, Vec<u8>) {
    stable_window(|| {
        let mut ta = primed(frame);
        let s0 = ta.debug_strip_raster_count();
        steps(&mut ta);
        Widget::mark_dirty(&mut ta);
        let got = paint_unlaid(&mut ta, W);
        (ta.debug_strip_raster_count() - s0, got, fresh(&ta))
    })
}

#[test]
fn an_opener_typed_and_laid_out_key_by_key_repaints_every_recoloured_row() {
    with_lcd(|| {
        for frame in [true, false] {
            let (strips, got, want) = run(frame, |ta| {
                key(ta, Key::Char('/'));
                ta.layout(Size::new(W, H));
                key(ta, Key::Char('*'));
                ta.layout(Size::new(W, H));
            });
            let what = format!("'/' and '*' laid out apart, frame {frame}");
            assert_same_pixels(&got, &want, W, &what);
            assert_eq!(strips, 1, "{what}: one strip");
        }
    });
}

#[test]
fn an_opener_painted_key_by_key_repaints_every_recoloured_row() {
    with_lcd(|| {
        for frame in [true, false] {
            let (strips, got, want) = run(frame, |ta| {
                key(ta, Key::Char('/'));
                show(ta);
                key(ta, Key::Char('*'));
                ta.layout(Size::new(W, H));
            });
            let what = format!("'/' painted, then '*', frame {frame}");
            assert_same_pixels(&got, &want, W, &what);
            assert_eq!(strips, 2, "{what}: a strip for each key");
        }
    });
}

#[test]
fn an_edit_after_the_layout_that_planned_an_opener_is_not_left_stale() {
    with_lcd(|| {
        for frame in [true, false] {
            let (_, got, want) = run(frame, |ta| {
                key(ta, Key::Char('/'));
                key(ta, Key::Char('*'));
                ta.layout(Size::new(W, H));
                // Another edit, far below, before the paint.
                for _ in 0..6 {
                    key(ta, Key::ArrowDown);
                }
                key(ta, Key::Char('x'));
            });
            assert_same_pixels(&got, &want, W, &format!("edit after layout, frame {frame}"));
        }
    });
}

#[test]
fn closing_the_comment_repaints_every_row_it_uncolours() {
    with_lcd(|| {
        for frame in [true, false] {
            let (strips, got, want) = run(frame, |ta| {
                key(ta, Key::Char('/'));
                key(ta, Key::Char('*'));
                show(ta);
                key(ta, Key::Backspace);
                ta.layout(Size::new(W, H));
            });
            let what = format!("opener deleted, frame {frame}");
            assert_same_pixels(&got, &want, W, &what);
            assert_eq!(
                strips, 2,
                "{what}: a strip for the opener and one for the delete"
            );
        }
    });
}
