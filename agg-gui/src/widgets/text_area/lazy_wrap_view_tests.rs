//! Tests that what the caret and the view read of a text wrapped only where
//! it is seen (`lazy_wrap.rs`) is what a whole wrap gives:
//!
//! - ArrowUp and ArrowDown, PageUp and PageDown, and Home and End on a
//!   wrapped row land where they land over the text wrapped whole, wherever
//!   the view is when the key comes: the caret's lines and the lines a move
//!   reaches are wrapped for real before their rows are read
//!   ([`TextArea::resolve_for_caret`]). A layout wraps the caret's lines
//!   itself, so the setups put the caret on a far line through the shared
//!   `TextEditState` (as an app's own buttons set it), with no layout
//!   between that and the key: the key finds the caret's lines estimated.
//! - A view scrolled to the end (by the scroll bar, the wheel or the offset
//!   set) shows the last row at the bottom once the lines in it are wrapped
//!   for real: the bottom stays put rather than the top.
//!
//! The helpers are shared with `lazy_wrap_tests.rs`.

use super::lazy_wrap_tests::{area, estimated, key, misjudged, rows_in_view, ui_font, H, W};
use super::*;
use crate::event::{Event, Key, Modifiers, MouseButton};
use crate::widget::{paint_subtree, Widget};

/// Lay out and paint at `width`, as a frame does.
fn frame_at(ta: &mut TextArea, width: f64) {
    ta.layout(Size::new(width, H));
    let mut fb = crate::framebuffer::Framebuffer::new(width as u32, H as u32);
    let mut ctx = crate::gfx_ctx::GfxCtx::new(&mut fb);
    paint_subtree(ta, &mut ctx);
}

/// Two areas over `text`, each taken through `setup` (which lays them out at
/// `width`); the second then has every line wrapped, the reference.
fn lazy_and_whole(text: &str, width: f64, setup: impl Fn(&mut TextArea)) -> (TextArea, TextArea) {
    let mut lazy = area(ui_font(), text.to_string());
    let mut whole = area(ui_font(), text.to_string());
    setup(&mut lazy);
    setup(&mut whole);
    whole.wrap_everything();
    frame_at(&mut whole, width);
    (lazy, whole)
}

/// Press each of `keys` on both areas, a frame after each, and compare
/// where the caret lands.
fn press_both(lazy: &mut TextArea, whole: &mut TextArea, width: f64, keys: &[Key], what: &str) {
    for (n, k) in keys.iter().enumerate() {
        for ta in [&mut *lazy, &mut *whole] {
            key(ta, k.clone(), false);
            frame_at(ta, width);
        }
        assert_eq!(
            lazy.edit.borrow().cursor,
            whole.edit.borrow().cursor,
            "{what}: after key {n} ({k:?})"
        );
    }
}

/// A line about 4000 lines down `misjudged(8_000)` that wraps, of wide
/// letters an estimate gives too few rows.
const FAR_LINE: usize = 4_004;

/// Put the caret (and the anchor) at byte `at` through the shared
/// `TextEditState`, as an app's own buttons do, with no layout after it.
fn put_caret(ta: &mut TextArea, at: usize) {
    let mut st = ta.edit.borrow_mut();
    st.cursor = at;
    st.anchor = at;
}

/// The area laid out with the caret at the start and the view at the top,
/// then the caret put at the end of the text: the lines there are estimated.
fn caret_put_at_the_end(ta: &mut TextArea) {
    put_caret(ta, 0);
    frame_at(ta, W);
    let end = ta.text().len();
    put_caret(ta, end);
}

/// The view scrolled to the top and the area narrowed by 37 px, which
/// estimates every line again but those in view and the caret's (at the
/// end), then the caret put `into` bytes into [`FAR_LINE`]: an estimated
/// line.
fn caret_far_then_narrowed(into: usize) -> impl Fn(&mut TextArea) {
    move |ta: &mut TextArea| {
        frame_at(ta, W);
        ta.set_scroll_offset(0.0);
        frame_at(ta, W);
        frame_at(ta, W - 37.0);
        let start = ta.wrap_cache.index().line_start(FAR_LINE);
        put_caret(ta, start + into);
    }
}

#[test]
fn arrow_up_from_a_caret_at_the_end_of_a_text_opened_at_the_top() {
    let text = misjudged(8_000);
    let (mut lazy, mut whole) = lazy_and_whole(&text, W, caret_put_at_the_end);
    let last = lazy.wrap_cache.index().line_count() - 1;
    assert_eq!(estimated(&lazy, last - 2..last + 1), 3, "setup: estimated");
    let keys = [Key::ArrowUp, Key::ArrowUp];
    press_both(&mut lazy, &mut whole, W, &keys, "ArrowUp");
}

#[test]
fn arrow_down_from_a_far_caret_after_the_width_changed() {
    let text = misjudged(8_000);
    let narrow = W - 37.0;
    let (mut lazy, mut whole) = lazy_and_whole(&text, narrow, caret_far_then_narrowed(30));
    let line = FAR_LINE;
    assert_eq!(estimated(&lazy, line..line + 2), 2, "setup: estimated");
    let keys = [Key::ArrowDown, Key::ArrowDown];
    press_both(&mut lazy, &mut whole, narrow, &keys, "ArrowDown");
}

#[test]
fn page_up_from_a_caret_at_the_end_of_a_text_opened_at_the_top() {
    let text = misjudged(8_000);
    let (mut lazy, mut whole) = lazy_and_whole(&text, W, caret_put_at_the_end);
    let keys = [Key::PageUp, Key::PageUp];
    press_both(&mut lazy, &mut whole, W, &keys, "PageUp");
}

#[test]
fn page_down_from_a_far_caret_after_the_width_changed() {
    let text = misjudged(8_000);
    let narrow = W - 37.0;
    for into in [5, 30, 55] {
        let (mut lazy, mut whole) = lazy_and_whole(&text, narrow, caret_far_then_narrowed(into));
        let keys = [Key::PageDown, Key::PageDown];
        let what = format!("PageDown from {into} bytes in");
        press_both(&mut lazy, &mut whole, narrow, &keys, &what);
    }
}

#[test]
fn home_and_end_on_a_wrapped_row_out_of_view() {
    // The caret on the first row of the far line for End, on a later one
    // for Home: rows an estimate splits elsewhere.
    let text = misjudged(8_000);
    let narrow = W - 37.0;
    for (k, into) in [(Key::End, 15), (Key::Home, 40)] {
        let (mut lazy, mut whole) = lazy_and_whole(&text, narrow, caret_far_then_narrowed(into));
        let what = format!("{k:?}");
        press_both(&mut lazy, &mut whole, narrow, &[k], &what);
    }
}

/// Lines of wide letters an average advance misjudges, `"WMWM MWWM "`
/// repeated.
fn wide_letters(lines: usize) -> String {
    (0..lines)
        .map(|i| "WMWM MWWM ".repeat(2 + i % 9))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The last row shows at the bottom of the view.
fn assert_shows_the_end(ta: &TextArea, what: &str) {
    let rows = ta.row_count();
    assert_eq!(
        rows_in_view(ta).end,
        rows,
        "{what}: the view shows {:?} of {rows} rows",
        rows_in_view(ta)
    );
    assert!(ta.vbar.at_end(ta.inner_height()), "{what}: at the end");
}

#[test]
fn an_offset_set_to_the_end_shows_the_last_row() {
    let mut ta = area(ui_font(), wide_letters(8_000));
    frame_at(&mut ta, W);
    ta.set_scroll_offset(ta.max_scroll_y());
    frame_at(&mut ta, W);
    assert_shows_the_end(&ta, "set_scroll_offset(max)");
}

#[test]
fn a_scroll_bar_dragged_to_the_end_shows_the_last_row() {
    let mut ta = area(ui_font(), wide_letters(8_000));
    frame_at(&mut ta, W);
    // At the top the thumb's upper end is at the top of the track (Y-up).
    let x = W - 4.0;
    let thumb = Point::new(x, H - ta.padding - 2.0);
    let press = |pos| Event::MouseDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    };
    ta.on_event(&press(thumb));
    assert!(ta.vbar.dragging, "setup: the thumb is held");
    ta.on_event(&Event::MouseMove {
        pos: Point::new(x, -10_000.0),
    });
    frame_at(&mut ta, W);
    assert_shows_the_end(&ta, "dragged to the end");
    ta.on_event(&Event::MouseUp {
        pos: Point::new(x, -10_000.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    frame_at(&mut ta, W);
    assert_shows_the_end(&ta, "released at the end");
}

#[test]
fn the_wheel_at_the_end_shows_the_last_row() {
    // Several notches in one frame (a fast spin) reach the end past the
    // lines the last layout wrapped for real.
    let mut ta = area(ui_font(), wide_letters(8_000));
    frame_at(&mut ta, W);
    ta.set_scroll_offset(ta.max_scroll_y() - 4.0 * ta.inner_height());
    frame_at(&mut ta, W);
    for _ in 0..40 {
        ta.on_event(&Event::MouseWheel {
            pos: Point::new(W / 2.0, H / 2.0),
            delta_y: -1.0,
            delta_x: 0.0,
            modifiers: Modifiers::default(),
        });
    }
    assert!(ta.vbar.at_end(ta.inner_height()), "setup: at the end");
    frame_at(&mut ta, W);
    assert_shows_the_end(&ta, "the wheel at the end");
    // And a notch more at the end, a frame after it.
    ta.on_event(&Event::MouseWheel {
        pos: Point::new(W / 2.0, H / 2.0),
        delta_y: -1.0,
        delta_x: 0.0,
        modifiers: Modifiers::default(),
    });
    frame_at(&mut ta, W);
    assert_shows_the_end(&ta, "a notch more");
}
