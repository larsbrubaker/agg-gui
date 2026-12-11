//! Caret-move tests for [`TextArea`]'s cached text band, driven through the
//! real `on_event` path an app uses, on a focused area (the caret overlay
//! draws), framed and frameless (both on the over-scan band and its strips;
//! the frameless one clips the band blit to its padded inner rows).
//!
//! The collapsed caret paints in `paint_overlay`, never into the cached
//! bitmap, so moving it by a key or a click changes none of the bitmap's
//! pixels: no raster may run, and the window (bitmap plus overlay) must equal
//! a fresh area painted once in the new state ([`fresh_reference`]), caret
//! included. A move that creates, changes or clears a selection changes the
//! bitmap and must repaint it exactly. A caret move mixed with edits keeps the
//! edits' strip. And a move that scrolls must settle in the layout after it:
//! a scroll offset that moves again on the following frame, with no event,
//! re-rasters an area whose raster follows the live offset.
//!
//! Helpers come from `band_tests.rs` and `edit_strip_tests.rs`.

use super::band_tests::{font, stable_window, tall_doc};
use super::edit_strip_tests::{
    assert_same_pixels, fresh_reference, key, line_start, paint_fresh, paint_unlaid, set_caret, H,
    W,
};
use super::*;
use crate::event::{Event, Key, Modifiers, MouseButton};
use crate::geometry::Point;

/// A focused area holding [`tall_doc`], framed or not, with the caret
/// collapsed at `caret`, laid out and painted until nothing is pending.
fn focused_area(word_wrap: bool, frame: bool, caret: usize) -> TextArea {
    let mut ta = TextArea::new(font())
        .with_font_size(13.0)
        .with_word_wrap(word_wrap)
        .with_frame(frame)
        .with_text(tall_doc());
    ta.layout(Size::new(W, H));
    set_caret(&ta, caret);
    ta.on_event(&Event::FocusGained);
    paint_fresh(&mut ta, W);
    paint_fresh(&mut ta, W);
    assert!(ta.band.active, "frame {frame}: the overflowing area bands");
    ta
}

/// The line pitch of [`focused_area`]'s text, as its layout finds it.
fn line_pitch() -> f64 {
    let mut ta = TextArea::new(font())
        .with_font_size(13.0)
        .with_text(tall_doc());
    ta.layout(Size::new(W, H));
    ta.cached_line_h
}

fn shift_key(ta: &mut TextArea, k: Key) {
    ta.on_event(&Event::KeyDown {
        key: k,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    });
}

/// A left click (press and release) at widget-local `pos`.
fn click(ta: &mut TextArea, pos: Point) {
    let modifiers = Modifiers::default();
    let button = MouseButton::Left;
    ta.on_event(&Event::MouseDown {
        pos,
        button,
        modifiers,
    });
    ta.on_event(&Event::MouseUp {
        pos,
        button,
        modifiers,
    });
}

/// Something done to the area between two paints.
type Action = dyn Fn(&mut TextArea);

/// One step's outcome: rasters and strip rasters its paint ran, its pixels
/// and the fresh reference's.
struct Step {
    rasters: u64,
    strips: u64,
    got: Vec<u8>,
    want: Vec<u8>,
}

/// On a fresh focused area (see [`focused_area`]) under a clock standing
/// still (so the caret's blink phase is the same in every paint), run each of
/// `steps` and paint after it. Returns each step's outcome.
fn run_steps(word_wrap: bool, frame: bool, caret: usize, steps: &[&Action]) -> Vec<Step> {
    let _clock = crate::clock::scoped_virtual(None);
    stable_window(|| {
        let mut ta = focused_area(word_wrap, frame, caret);
        steps
            .iter()
            .map(|step| {
                let (r0, s0) = (ta.debug_raster_count(), ta.debug_strip_raster_count());
                step(&mut ta);
                let got = paint_fresh(&mut ta, W);
                Step {
                    rasters: ta.debug_raster_count() - r0,
                    strips: ta.debug_strip_raster_count() - s0,
                    got,
                    want: fresh_reference(&ta, W),
                }
            })
            .collect()
    })
}

/// Every combination of word wrap and frame.
const MODES: [(bool, bool); 4] = [(true, true), (true, false), (false, true), (false, false)];

#[test]
fn collapsed_caret_moves_by_key_raster_nothing() {
    let keys = [
        Key::ArrowRight,
        Key::ArrowLeft,
        Key::ArrowDown,
        Key::ArrowUp,
        Key::End,
        Key::Home,
    ];
    for (wrap, frame) in MODES {
        let steps: Vec<Box<Action>> = keys
            .iter()
            .map(|k| {
                let k = k.clone();
                Box::new(move |ta: &mut TextArea| key(ta, k.clone())) as Box<Action>
            })
            .collect();
        let refs: Vec<&Action> = steps.iter().map(|s| s.as_ref()).collect();
        for (k, step) in keys
            .iter()
            .zip(run_steps(wrap, frame, line_start(5) + 3, &refs))
        {
            let what = format!("{k:?}, word wrap {wrap}, frame {frame}");
            assert_eq!(step.rasters, 0, "{what}: a caret move rasters nothing");
            assert_same_pixels(&step.got, &step.want, W, &what);
        }
    }
}

#[test]
fn a_click_that_places_the_caret_rasters_nothing() {
    for (wrap, frame) in MODES {
        let at = |x: f64, line: f64| {
            move |ta: &mut TextArea| {
                // Far enough apart in time not to count as a double click.
                crate::clock::advance(std::time::Duration::from_millis(1000));
                let pitch = ta.cached_line_h;
                click(ta, Point::new(x, H - 8.0 - pitch * line - 9.0));
            }
        };
        let (a, b, c) = (at(60.0, 2.0), at(150.0, 7.0), at(30.0, 11.0));
        let steps = run_steps(wrap, frame, line_start(5) + 3, &[&a, &b, &c]);
        for (i, step) in steps.iter().enumerate() {
            let what = format!("click {i}, word wrap {wrap}, frame {frame}");
            assert_eq!(step.rasters, 0, "{what}: placing the caret rasters nothing");
            assert_same_pixels(&step.got, &step.want, W, &what);
        }
    }
}

#[test]
fn selection_changes_repaint_exactly() {
    for (wrap, frame) in MODES {
        let create = |ta: &mut TextArea| shift_key(ta, Key::ArrowRight);
        let extend = |ta: &mut TextArea| shift_key(ta, Key::ArrowDown);
        let shrink = |ta: &mut TextArea| shift_key(ta, Key::ArrowLeft);
        let clear = |ta: &mut TextArea| key(ta, Key::ArrowRight);
        let steps = run_steps(
            wrap,
            frame,
            line_start(5) + 3,
            &[&create, &extend, &shrink, &clear],
        );
        for (name, step) in ["create", "extend", "shrink", "clear"].iter().zip(steps) {
            let what = format!("selection {name}, word wrap {wrap}, frame {frame}");
            assert!(step.rasters > 0, "{what}: the selection band repaints");
            assert_same_pixels(&step.got, &step.want, W, &what);
        }
    }
}

#[test]
fn typing_in_a_focused_area_repaints_only_its_strip() {
    for wrap in [true, false] {
        let typed = |ta: &mut TextArea| key(ta, Key::Char('x'));
        let erased = |ta: &mut TextArea| key(ta, Key::Backspace);
        let steps = run_steps(wrap, true, line_start(5) + 3, &[&typed, &erased]);
        for (name, step) in ["typed key", "Backspace"].iter().zip(steps) {
            let what = format!("{name}, focused, word wrap {wrap}");
            assert_eq!(
                (step.rasters, step.strips),
                (1, 1),
                "{what}: one strip repaint"
            );
            assert_same_pixels(&step.got, &step.want, W, &what);
        }
    }
}

#[test]
fn caret_moves_mixed_with_edits_keep_the_strip() {
    for wrap in [true, false] {
        let moved = |ta: &mut TextArea| {
            key(ta, Key::ArrowDown);
            key(ta, Key::ArrowRight);
        };
        let typed = |ta: &mut TextArea| key(ta, Key::Char('x'));
        let typed_then_moved = |ta: &mut TextArea| {
            key(ta, Key::Char('y'));
            key(ta, Key::ArrowDown);
            key(ta, Key::ArrowLeft);
        };
        let steps = run_steps(
            wrap,
            true,
            line_start(5) + 3,
            &[&moved, &typed, &typed_then_moved],
        );
        let names = [
            "caret move",
            "edit after a caret move",
            "caret move after an edit",
        ];
        let expected = [(0, 0), (1, 1), (1, 1)];
        for ((name, want), step) in names.iter().zip(expected).zip(steps) {
            let what = format!("{name}, word wrap {wrap}");
            assert_eq!((step.rasters, step.strips), want, "{what}: rasters, strips");
            assert_same_pixels(&step.got, &step.want, W, &what);
        }
    }
}

#[test]
fn a_caret_move_between_layout_and_paint_keeps_the_planned_strip() {
    for wrap in [true, false] {
        let _clock = crate::clock::scoped_virtual(None);
        let (strips, got, want) = stable_window(|| {
            let mut ta = focused_area(wrap, true, line_start(5) + 3);
            let s0 = ta.debug_strip_raster_count();
            key(&mut ta, Key::Char('x'));
            ta.layout(Size::new(W, H));
            // The caret moves after the layout planned the strip.
            key(&mut ta, Key::ArrowDown);
            key(&mut ta, Key::ArrowRight);
            Widget::mark_dirty(&mut ta);
            let got = paint_unlaid(&mut ta, W);
            (
                ta.debug_strip_raster_count() - s0,
                got,
                fresh_reference(&ta, W),
            )
        });
        assert_eq!(strips, 1, "word wrap {wrap}: the planned strip still holds");
        assert_same_pixels(
            &got,
            &want,
            W,
            &format!("move after layout, word wrap {wrap}"),
        );
    }
}

#[test]
fn caret_moves_while_scrolled_inside_the_band_raster_nothing() {
    for wrap in [true, false] {
        let _clock = crate::clock::scoped_virtual(None);
        let steps = stable_window(|| {
            let mut ta = focused_area(wrap, true, line_start(9) + 3);
            let anchor = ta.band.anchor;
            ta.set_scroll_offset(60.0);
            paint_fresh(&mut ta, W);
            assert_eq!(ta.band.anchor, anchor, "the scroll stays inside the band");
            [Key::ArrowDown, Key::ArrowRight, Key::ArrowUp, Key::End]
                .into_iter()
                .map(|k| {
                    let r0 = ta.debug_raster_count();
                    key(&mut ta, k);
                    let got = paint_fresh(&mut ta, W);
                    assert_eq!(ta.vbar.offset, 60.0, "the caret stays in view");
                    (ta.debug_raster_count() - r0, got, fresh_reference(&ta, W))
                })
                .collect::<Vec<_>>()
        });
        for (i, (rasters, got, want)) in steps.iter().enumerate() {
            let what = format!("move {i} scrolled, word wrap {wrap}");
            assert_eq!(*rasters, 0, "{what}: a caret move rasters nothing");
            assert_same_pixels(got, want, W, &what);
        }
    }
}

/// A caret move that scrolls the view leaves the offset where the next
/// layout keeps it: no second scroll (and, where the raster follows the live
/// offset, no second raster) on the frame after, with no event between.
#[test]
fn a_caret_move_that_scrolls_settles_in_one_frame() {
    for (wrap, frame) in MODES {
        let _clock = crate::clock::scoped_virtual(None);
        let lines_in_view = ((H - 16.0) / line_pitch()) as usize;
        let (frames, last_offset) = stable_window(|| {
            let mut ta = focused_area(wrap, frame, line_start(lines_in_view - 1) + 3);
            let frames: Vec<_> = (0..12)
                .map(|_| {
                    key(&mut ta, Key::ArrowDown);
                    paint_fresh(&mut ta, W);
                    let (offset, r0) = (ta.vbar.offset, ta.debug_raster_count());
                    let got = paint_fresh(&mut ta, W);
                    let settled = (ta.vbar.offset, ta.debug_raster_count() - r0);
                    (offset, settled, got, fresh_reference(&ta, W))
                })
                .collect();
            (frames, ta.vbar.offset)
        });
        for (down, (offset, (settled, rasters), got, want)) in frames.iter().enumerate() {
            let what = format!("Down {down}, word wrap {wrap}, frame {frame}");
            assert_eq!(settled, offset, "{what}: the offset settles");
            assert_eq!(*rasters, 0, "{what}: no second raster");
            assert_same_pixels(got, want, W, &what);
        }
        assert!(last_offset > 0.0, "the Downs scrolled the view");
    }
}
