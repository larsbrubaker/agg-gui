//! Tests for the over-scan band (`band.rs`) at a document end that is not a
//! whole pixel. The live scroll offset always settles on a whole pixel
//! ([`crate::widgets::scrollbar::settle_scroll_offset`]): clamped to the
//! scroll range, then rounded, so where `max_scroll_y()` ends on a half pixel
//! the offset at the end is half a pixel past it. The band anchors on that
//! same settled offset, so at device scale 1 its blit moves by whole pixels
//! and shows exactly what a fresh raster at the live offset shows, at the
//! end and at every whole-pixel offset inside the band above it.
//!
//! The documents here have a line pitch of 17.55 px (13 px text): 210 lines
//! end on a half pixel (`max_scroll_y()` 3401.5 in a 300 px area with 8 px
//! padding) and 209 lines end at .95, which also rounds up. Each test asserts
//! that precondition so a change of font metrics cannot make it vacuous.
//!
//! The reference is a fresh area in the same state, compared pixel for
//! pixel over a striped background: for a frameless area its unbanded
//! raster (`frameless_band_tests.rs`'s `unbanded_reference`), for a framed
//! one a band anchored at the live offset ([`anchored_reference`]).

use super::band_tests::{font, stable_window};
use super::edit_strip_tests::{key, set_caret, H, W};
use super::frameless_band_tests::{assert_unbanded, show, with_lcd};
use super::*;
use crate::event::{Event, Key, Modifiers};

/// Padding of every area here.
const PAD: f64 = 8.0;

/// A document of `n` short lines, none of which wraps at the test width.
fn doc(n: usize) -> String {
    (0..n)
        .map(|i| format!("line number {i} with some content"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// An area of `text` at 13 px with [`PAD`], laid out once (not painted).
fn area(frame: bool, wrap: bool, text: &str) -> TextArea {
    padded_area(frame, wrap, PAD, text)
}

/// As [`area`], with `padding`.
fn padded_area(frame: bool, wrap: bool, padding: f64, text: &str) -> TextArea {
    let mut ta = TextArea::new(font())
        .with_font_size(13.0)
        .with_word_wrap(wrap)
        .with_padding(padding)
        .with_frame(frame)
        .with_text(text);
    ta.layout(Size::new(W, H));
    ta
}

/// The fractional part of `ta`'s scroll range, to 1e-6.
fn max_fraction(ta: &TextArea) -> f64 {
    let max = ta.max_scroll_y();
    ((max - max.floor()) * 1e6).round() / 1e6
}

/// The band anchor sits on the settled live offset, on a whole pixel, and
/// the over-scan stays inside what the settled offset can reach.
fn assert_anchor_settled(ta: &TextArea, what: &str) {
    let end = ta.max_scroll_y().round();
    assert!(ta.band.active, "{what}: banded");
    assert_eq!(
        ta.band.anchor,
        ta.band.anchor.round(),
        "{what}: whole anchor"
    );
    assert!(
        ta.band.anchor <= end,
        "{what}: anchor within the settled range"
    );
    assert!(
        ta.band.anchor - ta.band.over_top >= 0.0,
        "{what}: over-scan top"
    );
    assert!(
        ta.band.anchor + ta.band.over_bottom <= end,
        "{what}: over-scan bottom"
    );
}

/// The last line is wholly inside the padded inner rows at the live offset:
/// the document end is not cut.
fn assert_last_line_visible(ta: &TextArea, what: &str) {
    let last = ta.cached_lines().len() - 1;
    let bottom = ta.line_top_y(last) - ta.cached_line_h;
    assert!(
        bottom >= ta.padding - 1e-9,
        "{what}: the last line's bottom {bottom} is above the padding {}",
        ta.padding
    );
}

/// The pixels of a fresh area in `a`'s state whose band is anchored at the
/// live offset, so its blit does not move: built as
/// [`super::frameless_band_tests::unbanded_reference`] builds its area, with
/// the band kept and re-planned at the live offset before its one paint.
fn anchored_reference(a: &TextArea) -> Vec<u8> {
    let st = a.edit.borrow().clone();
    let mut b = padded_area(a.frame, a.word_wrap, a.padding, &st.text);
    b.focused = a.focused;
    b.hovered = a.hovered;
    b.focus_time = a.focus_time;
    set_caret(&b, st.cursor);
    b.edit.borrow_mut().anchor = st.anchor;
    b.layout(Size::new(W, H));
    b.vbar = a.vbar;
    b.layout(Size::new(W, H));
    b.vbar = a.vbar;
    b.h_offset = a.h_offset;
    b.band.active = false;
    let pixels = show(&mut b, 1.0);
    assert_eq!(b.debug_raster_count(), 1, "the reference rasters once");
    assert_eq!(
        b.band.anchor,
        b.scroll_offset(),
        "the reference blits in place"
    );
    pixels
}

/// `ta`'s pixels equal a fresh raster's at the live offset: for a frameless
/// area the unbanded raster, for a framed one a band anchored there (a
/// framed band paints its padding ring and border in the overlay, which the
/// unbanded raster paints into its buffer, so their pixels differ anyway).
fn assert_fresh(ta: &TextArea, got: &[u8], what: &str) {
    if ta.frame {
        let want = anchored_reference(ta);
        super::edit_strip_tests::assert_same_pixels(got, &want, W, what);
    } else {
        assert_unbanded(ta, got, 1.0, what);
    }
}

/// Two more layouts and paints with nothing changed raster nothing.
fn assert_idle(ta: &mut TextArea, what: &str) {
    for frame in [2, 3] {
        let r0 = ta.debug_raster_count();
        let got = show(ta, 1.0);
        assert_eq!(ta.debug_raster_count(), r0, "{what}: idle frame {frame}");
        assert_fresh(ta, &got, &format!("{what}, idle frame {frame}"));
    }
}

/// Scroll up from the end one whole pixel at a time for 40 px, then to the
/// last two whole pixels the band reaches above it, all inside the band: no
/// raster, and the fresh raster's pixels at each offset.
fn sweep_up_from_end(ta: &mut TextArea, what: &str) {
    let (anchor, end) = (ta.band.anchor, ta.scroll_offset());
    let top = (anchor - ta.band.over_top).ceil();
    let r0 = ta.debug_raster_count();
    let offsets = (1..=40).map(|k| end - k as f64).chain([top + 1.0, top]);
    for off in offsets {
        ta.set_scroll_offset(off);
        let got = show(ta, 1.0);
        let what = format!("{what}, offset {off}");
        assert_eq!(ta.scroll_offset(), off, "{what}");
        assert_eq!(ta.band.anchor, anchor, "{what}: inside the band");
        assert_fresh(ta, &got, &what);
    }
    assert_eq!(ta.debug_raster_count(), r0, "{what}: in-band scrolls blit");
}

/// Every framed/frameless, wrapped/unwrapped combination.
fn each_area(mut run: impl FnMut(bool, bool, String)) {
    for frame in [false, true] {
        for wrap in [false, true] {
            run(frame, wrap, format!("frame {frame}, word wrap {wrap}"));
        }
    }
}

#[test]
fn scrolling_to_a_half_pixel_end_shows_the_fresh_raster() {
    each_area(|frame, wrap, what| {
        stable_window(|| {
            let mut ta = area(frame, wrap, &doc(210));
            assert_eq!(max_fraction(&ta), 0.5, "{what}: the end is a half pixel");
            show(&mut ta, 1.0);
            ta.set_scroll_offset(f64::MAX);
            let got = show(&mut ta, 1.0);
            let what = format!("{what}, end");
            assert_eq!(ta.scroll_offset(), ta.max_scroll_y().round(), "{what}");
            assert_anchor_settled(&ta, &what);
            assert_eq!(ta.band.anchor, ta.scroll_offset(), "{what}: anchored");
            assert_last_line_visible(&ta, &what);
            assert_fresh(&ta, &got, &what);
            assert_idle(&mut ta, &what);
            sweep_up_from_end(&mut ta, &what);
        });
    });
}

/// A padding of 7.5 leaves an inner height of 285, so the over-scan margin
/// (half of it) is 142.5 and the over-scan above the end is fractional too:
/// the framework rounds it to whole physical rows and places the raster's
/// origin by the rounded value, so the text still lands on the fresh
/// raster's pixels.
#[test]
fn a_half_pixel_end_with_a_fractional_overscan_shows_the_fresh_raster() {
    each_area(|frame, wrap, what| {
        stable_window(|| {
            let mut ta = padded_area(frame, wrap, 7.5, &doc(210));
            assert_eq!(max_fraction(&ta), 0.5, "{what}: the end is a half pixel");
            ta.set_scroll_offset(f64::MAX);
            let got = show(&mut ta, 1.0);
            let what = format!("{what}, padding 7.5, end");
            assert_eq!(ta.band.over_top, 142.5, "{what}: a fractional over-scan");
            assert_anchor_settled(&ta, &what);
            assert_last_line_visible(&ta, &what);
            assert_fresh(&ta, &got, &what);
            assert_idle(&mut ta, &what);
            sweep_up_from_end(&mut ta, &what);
        });
    });
}

#[test]
fn wheeling_to_a_half_pixel_end_shows_the_fresh_raster() {
    each_area(|frame, wrap, what| {
        stable_window(|| {
            let mut ta = area(frame, wrap, &doc(210));
            assert_eq!(max_fraction(&ta), 0.5, "{what}: the end is a half pixel");
            ta.set_scroll_offset(ta.max_scroll_y() - 300.0);
            show(&mut ta, 1.0);
            for _ in 0..12 {
                super::frameless_band_tests::wheel(&mut ta, -1.0);
                show(&mut ta, 1.0);
            }
            let what = format!("{what}, wheeled to the end");
            assert_eq!(ta.scroll_offset(), ta.max_scroll_y().round(), "{what}");
            assert_anchor_settled(&ta, &what);
            let got = show(&mut ta, 1.0);
            assert_fresh(&ta, &got, &what);
            assert_idle(&mut ta, &what);
            sweep_up_from_end(&mut ta, &what);
        });
    });
}

#[test]
fn ctrl_end_to_a_half_pixel_end_shows_the_fresh_raster() {
    each_area(|frame, wrap, what| {
        let _clock = crate::clock::scoped_virtual(None);
        stable_window(|| {
            let mut ta = area(frame, wrap, &doc(210));
            assert_eq!(max_fraction(&ta), 0.5, "{what}: the end is a half pixel");
            ta.on_event(&Event::FocusGained);
            show(&mut ta, 1.0);
            ta.on_event(&Event::KeyDown {
                key: Key::End,
                modifiers: Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            });
            let got = show(&mut ta, 1.0);
            let what = format!("{what}, Ctrl+End");
            assert_eq!(ta.scroll_offset(), ta.max_scroll_y().round(), "{what}");
            assert_anchor_settled(&ta, &what);
            assert_last_line_visible(&ta, &what);
            assert_fresh(&ta, &got, &what);
            assert_idle(&mut ta, &what);
            sweep_up_from_end(&mut ta, &what);
        });
    });
}

/// Typing and deleting at a half-pixel end repaints strips at the settled
/// anchor, each matching the fresh raster.
#[test]
fn typing_at_a_half_pixel_end_strips_the_fresh_raster() {
    with_lcd(|| {
        each_area(|frame, wrap, what| {
            stable_window(|| {
                let text = doc(210);
                let mut ta = area(frame, wrap, &text);
                assert_eq!(max_fraction(&ta), 0.5, "{what}: the end is a half pixel");
                set_caret(&ta, text.len() - 3);
                ta.set_scroll_offset(f64::MAX);
                show(&mut ta, 1.0);
                for k in [Key::Char('x'), Key::Char('y'), Key::Backspace] {
                    let what = format!("{what}, {k:?}");
                    let (r0, s0) = (ta.debug_raster_count(), ta.debug_strip_raster_count());
                    key(&mut ta, k.clone());
                    let got = show(&mut ta, 1.0);
                    assert_eq!(
                        (
                            ta.debug_raster_count() - r0,
                            ta.debug_strip_raster_count() - s0
                        ),
                        (1, 1),
                        "{what}: one strip repaint"
                    );
                    assert_anchor_settled(&ta, &what);
                    assert_fresh(&ta, &got, &what);
                }
                assert_idle(&mut ta, &format!("{what}, typed"));
            });
        });
    });
}

/// An edit that changes the line count moves the end: from .95 (209 lines,
/// rounded up) to .5 (210 lines) and back. Each end re-anchors on the
/// settled offset and shows the fresh raster.
#[test]
fn an_edit_that_moves_the_end_to_a_half_pixel_shows_the_fresh_raster() {
    each_area(|frame, wrap, what| {
        stable_window(|| {
            let text = doc(209);
            let mut ta = area(frame, wrap, &text);
            assert_eq!(max_fraction(&ta), 0.95, "{what}: the end rounds up");
            set_caret(&ta, text.len());
            ta.set_scroll_offset(f64::MAX);
            let got = show(&mut ta, 1.0);
            assert_anchor_settled(&ta, &format!("{what}, 209 lines"));
            assert_fresh(&ta, &got, &format!("{what}, 209 lines"));
            for (k, fraction) in [(Key::Enter, 0.5), (Key::Backspace, 0.95)] {
                let what = format!("{what}, {k:?}");
                key(&mut ta, k.clone());
                let got = show(&mut ta, 1.0);
                assert_eq!(max_fraction(&ta), fraction, "{what}: the new end");
                assert_eq!(ta.scroll_offset(), ta.max_scroll_y().round(), "{what}");
                assert_anchor_settled(&ta, &what);
                assert_last_line_visible(&ta, &what);
                assert_fresh(&ta, &got, &what);
                assert_idle(&mut ta, &what);
            }
            sweep_up_from_end(&mut ta, &format!("{what}, after the edits"));
        });
    });
}
