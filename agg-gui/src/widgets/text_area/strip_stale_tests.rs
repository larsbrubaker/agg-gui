//! Stale-pixel tests for [`TextArea`]'s dirty-line-strip repaint (`band.rs`)
//! in the states a strip can meet besides the plain edit `edit_strip_tests.rs`
//! covers: the view scrolled inside the band (the buffer is rastered at the
//! band anchor, not the live offset), a muted range and a highlighter whose
//! colours ride on the lines, an event between the `layout` that plans a strip
//! and the `paint` that consumes it, several edits each laid out before one
//! paint, a `paint` with no `layout` before it, a
//! full repaint into the retained band buffer, and a host that rounds the
//! size `layout` returned before it sets the area's bounds (the same way on
//! every frame, or differently from one frame to the next).
//!
//! Every case compares, pixel for pixel, against a fresh area painted once in
//! the same state ([`fresh_reference`]): a strip may only ever save work, never
//! leave a pixel a full repaint would draw differently.

use super::band_tests::stable_window;
use super::edit_strip_tests::{
    assert_same_pixels, fresh_reference, key, line_start, paint_fresh, paint_unlaid, primed,
    primed_with, set_caret, H, W,
};
use super::*;
use crate::color::Color;
use crate::event::Key;
use crate::widget::Widget;

/// Prime an area, scroll it to `offset` (inside the band, so no re-anchor),
/// put the caret on line `line` and paint, then run `edit` and paint again.
/// Returns (strip repaints in the last paint, its pixels, the reference).
fn scrolled_edit(
    word_wrap: bool,
    offset: f64,
    line: usize,
    edit: impl Fn(&mut TextArea),
) -> (u64, Vec<u8>, Vec<u8>) {
    stable_window(|| {
        let mut ta = primed(word_wrap, 5);
        let anchor = ta.band.anchor;
        ta.set_scroll_offset(offset);
        set_caret(&ta, line_start(line) + 3);
        paint_fresh(&mut ta, W);
        assert_eq!(ta.band.anchor, anchor, "the scroll stays inside the band");
        assert!(
            (ta.vbar.offset - ta.band.anchor).abs() > 1.0,
            "the live offset differs from the band anchor"
        );
        let strips_before = ta.debug_strip_raster_count();
        edit(&mut ta);
        let got = paint_fresh(&mut ta, W);
        let strips = ta.debug_strip_raster_count() - strips_before;
        (strips, got, fresh_reference(&ta, W))
    })
}

#[test]
fn strip_repaint_while_scrolled_inside_the_band_matches_a_full_repaint() {
    for wrap in [true, false] {
        for offset in [17.0, 60.0, 100.3, 125.75] {
            // A line well inside the viewport at this offset.
            let line = (offset / 17.55) as usize + 6;
            let what = |e: &str| format!("{e}, offset {offset}, word wrap {wrap}");
            let (strips, got, want) = scrolled_edit(wrap, offset, line, |ta| {
                key(ta, Key::Char('x'));
            });
            assert_eq!(strips, 1, "{}: a strip repaint", what("typed key"));
            assert_same_pixels(&got, &want, W, &what("typed key"));
            let (strips, got, want) =
                scrolled_edit(wrap, offset, line, |ta| key(ta, Key::Backspace));
            assert_eq!(strips, 1, "{}: a strip repaint", what("Backspace"));
            assert_same_pixels(&got, &want, W, &what("Backspace"));
            let (strips, got, want) = scrolled_edit(wrap, offset, line, |ta| key(ta, Key::Enter));
            assert_eq!(strips, 1, "{}: a strip to the band bottom", what("Enter"));
            assert_same_pixels(&got, &want, W, &what("Enter"));
        }
    }
}

#[test]
fn typing_before_a_muted_range_repaints_the_lines_it_moves() {
    for wrap in [true, false] {
        let (strips, got, want) = stable_window(|| {
            // The owner has not moved the range yet: it still names the same
            // bytes, which now hold other text.
            let at = line_start(9) + 5;
            let range: muted::MutedRange = Rc::new(Cell::new(Some((at, at + 10))));
            let mut ta = primed_with(wrap, line_start(2) + 4, |ta| {
                ta.with_muted_range(Rc::clone(&range))
            });
            let strips_before = ta.debug_strip_raster_count();
            for c in ['a', 'b', 'c'] {
                key(&mut ta, Key::Char(c));
            }
            let got = paint_fresh(&mut ta, W);
            let strips = ta.debug_strip_raster_count() - strips_before;
            (strips, got, fresh_reference(&ta, W))
        });
        assert_eq!(strips, 1, "muted range, word wrap {wrap}: one strip");
        assert_same_pixels(&got, &want, W, &format!("muted range, word wrap {wrap}"));
    }
}

#[test]
fn strip_repaint_with_a_highlighter_matches_a_full_repaint() {
    let digits = |line: &str| -> Vec<(usize, usize, Color)> {
        line.char_indices()
            .filter(|(_, c)| c.is_ascii_digit())
            .map(|(i, _)| (i, i + 1, Color::rgb(0.8, 0.1, 0.1)))
            .collect()
    };
    for wrap in [true, false] {
        let (strips, got, want) = stable_window(|| {
            let mut ta = primed_with(wrap, line_start(3) + 4, |ta| ta.with_highlighter(digits));
            let strips_before = ta.debug_strip_raster_count();
            key(&mut ta, Key::Char('7'));
            let got = paint_fresh(&mut ta, W);
            let strips = ta.debug_strip_raster_count() - strips_before;
            (strips, got, fresh_reference(&ta, W))
        });
        assert_eq!(strips, 1, "word wrap {wrap}: a strip repaint");
        assert_same_pixels(&got, &want, W, &format!("highlighter, word wrap {wrap}"));
    }
}

#[test]
fn an_edit_between_layout_and_paint_is_not_left_stale() {
    for wrap in [true, false] {
        let (got, want) = stable_window(|| {
            let mut ta = primed(wrap, 5);
            key(&mut ta, Key::Char('x'));
            ta.layout(Size::new(W, edit_strip_tests::H));
            // Another edit lands before the paint the layout planned for.
            for _ in 0..8 {
                key(&mut ta, Key::ArrowDown);
            }
            key(&mut ta, Key::Char('y'));
            let got = paint_unlaid(&mut ta, W);
            (got, fresh_reference(&ta, W))
        });
        assert_same_pixels(
            &got,
            &want,
            W,
            &format!("edit after layout, word wrap {wrap}"),
        );
    }
}

#[test]
fn paint_without_a_layout_after_an_edit_is_correct() {
    for wrap in [true, false] {
        let (got, want) = stable_window(|| {
            let mut ta = primed(wrap, 5);
            key(&mut ta, Key::Char('x'));
            // The event dispatcher marks a widget that consumed an event dirty.
            Widget::mark_dirty(&mut ta);
            let got = paint_unlaid(&mut ta, W);
            (got, fresh_reference(&ta, W))
        });
        assert_same_pixels(
            &got,
            &want,
            W,
            &format!("edit, no layout, word wrap {wrap}"),
        );
        // The same after a strip paint has gone through.
        let (got, want) = stable_window(|| {
            let mut ta = primed(wrap, 5);
            key(&mut ta, Key::Char('x'));
            paint_fresh(&mut ta, W);
            key(&mut ta, Key::Char('y'));
            Widget::mark_dirty(&mut ta);
            let got = paint_unlaid(&mut ta, W);
            (got, fresh_reference(&ta, W))
        });
        assert_same_pixels(
            &got,
            &want,
            W,
            &format!("second edit, no layout, word wrap {wrap}"),
        );
    }
}

#[test]
fn full_repaint_into_the_retained_band_buffer_matches_a_fresh_one() {
    let (rasters, strips, got, want) = stable_window(|| {
        let mut ta = primed(true, 5);
        let (rasters_before, strips_before) =
            (ta.debug_raster_count(), ta.debug_strip_raster_count());
        // A hover change alone changes the signature but no line: the band
        // repaints whole, at the same size, so the retained buffer could be
        // reused.
        ta.hovered = true;
        let got = paint_fresh(&mut ta, W);
        let rasters = ta.debug_raster_count() - rasters_before;
        let strips = ta.debug_strip_raster_count() - strips_before;
        (rasters, strips, got, fresh_reference(&ta, W))
    });
    assert_eq!(
        (rasters, strips),
        (1, 0),
        "a hover change repaints the whole band"
    );
    assert_same_pixels(&got, &want, W, "full repaint");
}

/// Lay out at the fractional width `w`, then set the bounds a host that rounds
/// its children's rects gives, `w` rounded, and paint (as Notewell's editor
/// pane does). Returns the pixels.
fn paint_rounded(ta: &mut TextArea, w: f64) -> Vec<u8> {
    ta.layout(Size::new(w, H));
    ta.set_bounds(Rect::new(0.0, 0.0, w.round(), H));
    paint_unlaid(ta, w.round())
}

/// A host that rounds the bounds after `layout` changes the area's size
/// between the layout that plans a strip and the paint that uses it, the same
/// way on every frame. That is no change since the last raster, so a typed key
/// still repaints only its strip, framed or not, and the strip matches a fresh
/// area painted the same way.
#[test]
fn a_host_that_rounds_the_bounds_keeps_the_strip() {
    let w = W + 0.4;
    for frame in [true, false] {
        for wrap in [true, false] {
            let what = format!("frame {frame}, word wrap {wrap}");
            let (strips, got, want) = stable_window(|| {
                let mut ta = TextArea::new(super::band_tests::font())
                    .with_font_size(13.0)
                    .with_word_wrap(wrap)
                    .with_frame(frame)
                    .with_text(super::band_tests::tall_doc());
                ta.layout(Size::new(w, H));
                set_caret(&ta, line_start(5) + 3);
                paint_rounded(&mut ta, w);
                paint_rounded(&mut ta, w);
                let s0 = ta.debug_strip_raster_count();
                key(&mut ta, Key::Char('x'));
                let got = paint_rounded(&mut ta, w);
                let strips = ta.debug_strip_raster_count() - s0;
                let st = ta.edit.borrow().clone();
                let mut b = TextArea::new(super::band_tests::font())
                    .with_font_size(13.0)
                    .with_word_wrap(wrap)
                    .with_frame(frame)
                    .with_text(st.text.clone());
                b.layout(Size::new(w, H));
                set_caret(&b, st.cursor);
                paint_rounded(&mut b, w);
                let want = paint_rounded(&mut b, w);
                (strips, got, want)
            });
            assert_same_pixels(&got, &want, W, &what);
            assert_eq!(strips, 1, "{what}: a typed key repaints its strip");
        }
    }
}

/// A host that sets other rounded bounds on the next frame (here 400, then
/// 401 for the same layout width 400.4) changes the size the buffer is
/// painted at although `layout` signed the same size: the strip `layout`
/// planned would be painted into a buffer of the old size, so the edit takes
/// a full repaint, whose pixels match a fresh area painted at the new bounds.
#[test]
fn a_host_that_changes_the_rounded_bounds_takes_a_full_repaint() {
    let w = W + 0.4;
    let bounded = |ta: &mut TextArea, bw: f64| {
        ta.layout(Size::new(w, H));
        ta.set_bounds(Rect::new(0.0, 0.0, bw, H));
        paint_unlaid(ta, bw)
    };
    for frame in [true, false] {
        for wrap in [true, false] {
            let what = format!("frame {frame}, word wrap {wrap}");
            let (counts, got, want) = stable_window(|| {
                let build = |text: String| {
                    TextArea::new(super::band_tests::font())
                        .with_font_size(13.0)
                        .with_word_wrap(wrap)
                        .with_frame(frame)
                        .with_text(text)
                };
                let mut ta = build(super::band_tests::tall_doc());
                ta.layout(Size::new(w, H));
                set_caret(&ta, line_start(5) + 3);
                bounded(&mut ta, w.floor());
                bounded(&mut ta, w.floor());
                let (r0, s0) = (ta.debug_raster_count(), ta.debug_strip_raster_count());
                key(&mut ta, Key::Char('x'));
                let got = bounded(&mut ta, w.ceil());
                let counts = (
                    ta.debug_raster_count() - r0,
                    ta.debug_strip_raster_count() - s0,
                );
                let st = ta.edit.borrow().clone();
                let mut b = build(st.text.clone());
                b.layout(Size::new(w, H));
                set_caret(&b, st.cursor);
                bounded(&mut b, w.ceil());
                let want = bounded(&mut b, w.ceil());
                (counts, got, want)
            });
            assert_same_pixels(&got, &want, w.ceil(), &what);
            assert_eq!(counts, (1, 0), "{what}: one full repaint");
        }
    }
}

/// Two edits on lines far apart, each followed by a `layout` and neither by
/// a paint: the second layout finds only its own edit's re-wrap, but the
/// buffer shows neither, so the strip the paint repaints must cover both.
#[test]
fn edits_laid_out_one_at_a_time_before_a_paint_all_repaint() {
    for wrap in [true, false] {
        let (strips, got, want) = stable_window(|| {
            let mut ta = primed(wrap, 5);
            let s0 = ta.debug_strip_raster_count();
            key(&mut ta, Key::Char('x'));
            ta.layout(Size::new(W, H));
            for _ in 0..8 {
                key(&mut ta, Key::ArrowDown);
            }
            key(&mut ta, Key::Char('y'));
            ta.layout(Size::new(W, H));
            let got = paint_fresh(&mut ta, W);
            (
                ta.debug_strip_raster_count() - s0,
                got,
                fresh_reference(&ta, W),
            )
        });
        let what = format!("two laid-out edits, word wrap {wrap}");
        assert_same_pixels(&got, &want, W, &what);
        assert_eq!(strips, 1, "{what}: one strip covers both");
    }
}
