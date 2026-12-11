//! Tests that every way of setting [`TextArea`]'s scroll offset from outside
//! the scroll bar (`set_scroll_offset`, `scroll_rect_into_view`, the scroll
//! place a rebuilt area restores from its shared history) stores it where the
//! next layout keeps it (`scroll.rs`, `history.rs`).
//!
//! Each layout clamps the offset to the scroll range and rounds it to a whole
//! pixel (`ScrollbarAxis::clamp_offset`). An offset stored between whole
//! pixels is read as it is until then: by the scroll watch a sibling gutter
//! paints from, by `scroll_offset`, and by the band blit when the call lands
//! between a layout and its paint. The next layout then moves it under a
//! pixel, on a frame no event caused. So the offset a call stores must be
//! the one the frames after it keep, and a second frame with no event must
//! neither move it nor raster. Both frame modes run. Helpers come from
//! `band_tests.rs` and `edit_strip_tests.rs`.

use super::band_tests::{font, stable_window, tall_doc};
use super::edit_strip_tests::{paint_fresh, paint_unlaid, H, W};
use super::*;
use crate::widget::Widget;

/// A painted area holding [`tall_doc`], framed or not, with a scroll watch.
fn area(frame: bool) -> TextArea {
    let mut ta = TextArea::new(font())
        .with_font_size(13.0)
        .with_frame(frame)
        .with_text(tall_doc())
        .with_scroll_watch(Rc::new(RefCell::new(TextAreaScrollInfo::default())));
    paint_fresh(&mut ta, W);
    ta
}

/// The offsets one scroll goes through: as the call stored it, as the scroll
/// watch published it, as the first frame after it showed it and as a second
/// frame with no event kept it, plus the rasters that second frame ran.
struct Settle {
    stored: f64,
    published: f64,
    shown: f64,
    settled: f64,
    rasters: u64,
}

/// On a fresh area, run `scroll` (after a layout when `after_layout`, as a
/// host or the framework may between a layout and its paint; else before
/// it, as an event does), paint, then lay out and paint again.
fn settle(frame: bool, after_layout: bool, scroll: &dyn Fn(&mut TextArea)) -> Settle {
    stable_window(|| {
        let mut ta = area(frame);
        if after_layout {
            ta.layout(Size::new(W, H));
        }
        scroll(&mut ta);
        let stored = ta.scroll_offset();
        let published = ta
            .scroll_watch
            .as_ref()
            .map_or(-1.0, |w| w.borrow().offset_px);
        if after_layout {
            paint_unlaid(&mut ta, W);
        } else {
            paint_fresh(&mut ta, W);
        }
        let (shown, r0) = (ta.scroll_offset(), ta.debug_raster_count());
        paint_fresh(&mut ta, W);
        Settle {
            stored,
            published,
            shown,
            settled: ta.scroll_offset(),
            rasters: ta.debug_raster_count() - r0,
        }
    })
}

fn assert_settles(frame: bool, what: &str, scroll: impl Fn(&mut TextArea)) {
    for after_layout in [false, true] {
        let s = settle(frame, after_layout, &scroll);
        let what = format!("{what}, frame {frame}, after layout {after_layout}");
        assert!(s.stored > 0.0, "{what}: the call scrolled");
        assert_eq!(
            s.published, s.stored,
            "{what}: the watch has the stored offset"
        );
        assert_eq!(s.shown, s.stored, "{what}: the first frame keeps it");
        assert_eq!(s.settled, s.stored, "{what}: the second frame keeps it");
        if !after_layout {
            // A call between a layout and its paint reaches the bitmap of an
            // area whose raster follows the live offset only at the next
            // layout, so only the event path counts rasters.
            assert_eq!(s.rasters, 0, "{what}: no second raster");
        }
    }
}

#[test]
fn set_scroll_offset_settles_in_one_frame() {
    for frame in [true, false] {
        for offset in [37.4, 61.5, 120.75] {
            assert_settles(frame, &format!("set_scroll_offset({offset})"), |ta| {
                ta.set_scroll_offset(offset)
            });
        }
        assert_settles(frame, "set_scroll_offset(past the end)", |ta| {
            ta.set_scroll_offset(1e9)
        });
    }
}

#[test]
fn scroll_rect_into_view_settles_in_one_frame() {
    for frame in [true, false] {
        // Rects below the view (scroll down) and, after a scroll, above it
        // (scroll up), with edges between whole pixels.
        for (y, h) in [(-30.3, 12.6), (-75.55, 17.55)] {
            assert_settles(frame, &format!("rect at {y} below"), |ta| {
                ta.scroll_rect_into_view(Rect::new(20.0, y, 30.0, h));
            });
        }
        assert_settles(frame, "rect above", |ta| {
            ta.set_scroll_offset(200.0);
            paint_fresh(ta, W);
            let top = ta.bounds.height;
            ta.scroll_rect_into_view(Rect::new(20.0, top + 20.3, 30.0, 12.6));
        });
    }
}

/// Showing a rect keeps it wholly in view after the offset settles: the
/// rounding goes outward, as `ensure_cursor_visible`'s does.
#[test]
fn a_rect_scrolled_into_view_stays_wholly_visible() {
    for frame in [true, false] {
        let mut ta = area(frame);
        let (lo, hi) = (ta.padding, ta.bounds.height - ta.padding);
        let below = Rect::new(20.0, -30.3, 30.0, 12.6);
        ta.scroll_rect_into_view(below);
        let moved = ta.scroll_offset();
        paint_fresh(&mut ta, W);
        assert_eq!(ta.scroll_offset(), moved, "frame {frame}: settled");
        assert!(
            below.y + moved >= lo,
            "frame {frame}: the rect's bottom shows"
        );
        let above = Rect::new(20.0, hi + 20.3 - moved, 30.0, 12.6);
        let before = ta.scroll_offset();
        ta.scroll_rect_into_view(above);
        let shift = ta.scroll_offset() - before;
        assert!(
            above.y + above.height + shift <= hi,
            "frame {frame}: the rect's top shows"
        );
    }
}

/// An area rebuilt on a shared history returns to the place the last one
/// scrolled to (`history.rs`). At another font size that place is between
/// whole pixels; the restore settles it, so the first frame shows the offset
/// the frames after it keep and the scroll watch has it.
#[test]
fn a_restored_scroll_settles_in_one_frame() {
    for frame in [true, false] {
        let s = stable_window(|| {
            let edit = Rc::new(RefCell::new(
                crate::widgets::text_field_core::TextEditState {
                    text: tall_doc(),
                    ..Default::default()
                },
            ));
            let history = TextAreaHistory::new(edit);
            let mut first = TextArea::new(font())
                .with_font_size(13.0)
                .with_frame(frame)
                .with_history(history.clone());
            paint_fresh(&mut first, W);
            first.set_scroll_offset(611.0);
            paint_fresh(&mut first, W);
            let mut ta = TextArea::new(font())
                .with_font_size(14.0)
                .with_frame(frame)
                .with_history(history.clone())
                .with_scroll_watch(Rc::new(RefCell::new(TextAreaScrollInfo::default())));
            ta.layout(Size::new(W, H));
            let stored = ta.scroll_offset();
            let published = ta
                .scroll_watch
                .as_ref()
                .map_or(-1.0, |w| w.borrow().offset_px);
            paint_unlaid(&mut ta, W);
            let (shown, r0) = (ta.scroll_offset(), ta.debug_raster_count());
            paint_fresh(&mut ta, W);
            Settle {
                stored,
                published,
                shown,
                settled: ta.scroll_offset(),
                rasters: ta.debug_raster_count() - r0,
            }
        });
        let what = format!("restored scroll, frame {frame}");
        assert!(s.stored > 0.0, "{what}: the place was restored");
        assert_eq!(s.stored, s.stored.round(), "{what}: on a whole pixel");
        assert_eq!(s.published, s.stored, "{what}: the watch has it");
        assert_eq!(s.shown, s.stored, "{what}: the first frame keeps it");
        assert_eq!(s.settled, s.stored, "{what}: the second frame keeps it");
        assert_eq!(s.rasters, 0, "{what}: no second raster");
    }
}
