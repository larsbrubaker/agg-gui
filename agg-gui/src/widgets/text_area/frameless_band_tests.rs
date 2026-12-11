//! Tests for a frameless [`TextArea`] (`with_frame(false)`) on the over-scan
//! band (`band.rs`): a frameless area holding more text than it shows keeps
//! the band, so a scroll inside it is a blit and an edit a strip, and asks
//! the framework to clip the band blit to its padded inner rows
//! ([`Widget::backbuffer_band_clip_y`]), which is what hides the band rows
//! scrolled into the padding (a framed area paints its padding ring over
//! them instead; a transparent one cannot paint over anything).
//!
//! The reference is the unbanded raster: a fresh area in the same state with
//! its band switched off before its one paint ([`unbanded_reference`]),
//! which draws the text at the live offset clipped to the padded inner rect.
//! Every comparison is pixel for pixel, over a background of two colours in
//! stripes of a few physical rows, painted before the area as a host paints
//! behind it, so a row of the band shown in the wrong place, or a padding
//! row not clipped, shows.
//!
//! The guarantee: at device scale 1 a frameless banded area is identical to
//! the unbanded raster at every scroll offset (the band anchor and the live
//! offset are both settled on whole pixels, see `band.rs`), for strips,
//! caret moves, selections and sideways scrolls too, and at a document end
//! that is not a whole pixel (`band_end_tests.rs`). At a fractional scale
//! the band blit moves by whole physical pixels, and a whole logical pixel
//! is not one, so it is identical wherever the scroll since the band was
//! painted is a whole number of physical pixels (a multiple of 4 logical px
//! at 1.25, of 2 at 1.5), as for a framed area.
//!
//! Helpers come from `band_tests.rs` and `edit_strip_tests.rs`.

use super::band_tests::{font, stable_window, tall_doc};
use super::edit_strip_tests::{assert_same_pixels, key, line_start, set_caret, H, W};
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::widget::{paint_subtree, Widget};

/// The host's background: two colours far apart in every channel.
const BG_A: [u8; 4] = [30, 34, 46, 255];
const BG_B: [u8; 4] = [236, 214, 120, 255];
/// Physical rows per stripe of the background.
const STRIPE: usize = 3;

/// A framebuffer of `w` × `h` physical px filled with the striped
/// background.
fn background(w: u32, h: u32) -> Framebuffer {
    let mut fb = Framebuffer::new(w, h);
    for (i, px) in fb.pixels_mut().chunks_exact_mut(4).enumerate() {
        let row = i / w as usize;
        px.copy_from_slice(if (row / STRIPE) % 2 == 0 {
            &BG_A
        } else {
            &BG_B
        });
    }
    fb
}

/// Paint `ta` (no layout first) over the background at device scale `scale`.
fn paint_over_background(ta: &mut TextArea, scale: f64) -> Vec<u8> {
    let (w, h) = ((W * scale).round() as u32, (H * scale).round() as u32);
    let mut fb = background(w, h);
    {
        let mut ctx = GfxCtx::new(&mut fb);
        if scale != 1.0 {
            ctx.scale(scale, scale);
        }
        paint_subtree(ta, &mut ctx);
    }
    fb.pixels().to_vec()
}

/// Lay out and paint over the background.
pub(super) fn show(ta: &mut TextArea, scale: f64) -> Vec<u8> {
    ta.layout(Size::new(W, H));
    paint_over_background(ta, scale)
}

/// A frameless area of `doc` at 13 px with `padding`.
fn frameless(wrap: bool, padding: f64, doc: &str) -> TextArea {
    TextArea::new(font())
        .with_font_size(13.0)
        .with_word_wrap(wrap)
        .with_padding(padding)
        .with_frame(false)
        .with_text(doc)
}

/// The pixels a frameless area in `a`'s state painted before frameless
/// areas banded: a fresh area with `a`'s text, caret, selection, padding,
/// focus (and caret blink start), scroll bar and offsets, its band switched
/// off before its single paint, so it rasters the text at the live offset
/// clipped to the padded inner rect.
pub(super) fn unbanded_reference(a: &TextArea, scale: f64) -> Vec<u8> {
    let st = a.edit.borrow().clone();
    let mut b = TextArea::new(Arc::clone(&a.font))
        .with_font_size(a.font_size)
        .with_word_wrap(a.word_wrap)
        .with_padding(a.padding)
        .with_frame(a.frame)
        .with_text(st.text.clone());
    b.line_spacing = a.line_spacing;
    b.focused = a.focused;
    b.hovered = a.hovered;
    b.focus_time = a.focus_time;
    b.layout(Size::new(W, H));
    set_caret(&b, st.cursor);
    b.edit.borrow_mut().anchor = st.anchor;
    b.layout(Size::new(W, H));
    b.vbar = a.vbar;
    b.layout(Size::new(W, H));
    b.vbar = a.vbar;
    b.h_offset = a.h_offset;
    b.band.active = false;
    let pixels = paint_over_background(&mut b, scale);
    assert_eq!(b.debug_raster_count(), 1, "the reference rasters once");
    assert!(!b.band.active, "the reference is unbanded");
    pixels
}

/// `ta`'s pixels equal the unbanded reference's.
pub(super) fn assert_unbanded(ta: &TextArea, got: &[u8], scale: f64, what: &str) {
    let want = unbanded_reference(ta, scale);
    assert_same_pixels(got, &want, (W * scale).round(), what);
}

/// A wheel event delivered as `dispatch_event` delivers it (see
/// `band_tests.rs`): a consumed scroll marks the widget dirty.
pub(super) fn wheel(ta: &mut TextArea, delta_y: f64) {
    let before = crate::animation::invalidation_epoch();
    let result = ta.on_event(&Event::MouseWheel {
        pos: crate::geometry::Point::new(100.0, 75.0),
        delta_y,
        delta_x: 0.0,
        modifiers: Modifiers::default(),
    });
    if result.requests_redraw() || before != crate::animation::invalidation_epoch() {
        Widget::mark_dirty(ta);
    }
}

#[test]
fn an_overflowing_frameless_area_bands_and_clips_its_blit_to_the_padding() {
    for wrap in [true, false] {
        let mut ta = frameless(wrap, 8.0, &tall_doc());
        show(&mut ta, 1.0);
        assert!(ta.band.active, "word wrap {wrap}: a frameless area bands");
        assert!(ta.backbuffer_band().is_some(), "word wrap {wrap}: band");
        assert_eq!(
            ta.backbuffer_band_clip_y(),
            Some((8.0, H - 8.0)),
            "word wrap {wrap}: the blit shows the padded inner rows"
        );
        let mut framed = frameless(wrap, 8.0, &tall_doc()).with_frame(true);
        show(&mut framed, 1.0);
        assert!(framed.backbuffer_band().is_some());
        assert_eq!(
            framed.backbuffer_band_clip_y(),
            None,
            "word wrap {wrap}: a framed area hides its padding itself"
        );
    }
}

/// Whole-pixel offsets across the band around `anchor`: every pixel within
/// two line pitches of it (each place a line can straddle the top and the
/// bottom padding edge) and a coarse sweep out to both band edges.
fn in_band_offsets(ta: &TextArea, step: f64) -> Vec<f64> {
    let (anchor, top, bottom) = (ta.band.anchor, ta.band.over_top, ta.band.over_bottom);
    let near = (2.0 * ta.cached_line_h / step).ceil() as i64;
    let mut offsets: Vec<f64> = (-near..=near).map(|k| anchor + k as f64 * step).collect();
    let far = ((top.max(bottom)) / step).floor() as i64;
    offsets.extend((-far..=far).step_by(7).map(|k| anchor + k as f64 * step));
    offsets.push(anchor - (top / step).floor() * step);
    offsets.push(anchor + (bottom / step).floor() * step);
    offsets.retain(|o| *o >= anchor - top && *o <= anchor + bottom);
    offsets
}

/// Scroll a frameless area to each of `offsets` inside its band at
/// `scale`: no raster, and the pixels of the unbanded raster.
fn sweep(ta: &mut TextArea, scale: f64, step: f64, what: &str) {
    let anchor = ta.band.anchor;
    let r0 = ta.debug_raster_count();
    for off in in_band_offsets(ta, step) {
        ta.set_scroll_offset(off);
        let got = show(ta, scale);
        assert_eq!(ta.scroll_offset(), off, "{what}: offset {off}");
        assert_eq!(
            ta.band.anchor, anchor,
            "{what}: offset {off} is in the band"
        );
        assert_unbanded(ta, &got, scale, &format!("{what}, offset {off}"));
    }
    assert_eq!(ta.debug_raster_count(), r0, "{what}: in-band scrolls blit");
}

#[test]
fn in_band_scrolls_blit_the_unbanded_pixels() {
    for wrap in [true, false] {
        for padding in [8.0, 5.0, 0.0] {
            let what = format!("word wrap {wrap}, padding {padding}");
            stable_window(|| {
                let mut ta = frameless(wrap, padding, &tall_doc());
                show(&mut ta, 1.0);
                ta.set_scroll_offset(1200.0);
                show(&mut ta, 1.0);
                sweep(&mut ta, 1.0, 1.0, &what);
            });
        }
    }
}

#[test]
fn in_band_scrolls_at_the_document_top_blit_the_unbanded_pixels() {
    for wrap in [true, false] {
        stable_window(|| {
            let mut ta = frameless(wrap, 8.0, &tall_doc());
            show(&mut ta, 1.0);
            assert_eq!(ta.band.anchor, 0.0);
            sweep(&mut ta, 1.0, 1.0, &format!("top, word wrap {wrap}"));
        });
    }
}

#[test]
fn wheel_notches_inside_the_band_blit_and_leaving_it_rasters_once() {
    for wrap in [true, false] {
        stable_window(|| {
            let mut ta = frameless(wrap, 8.0, &tall_doc());
            ta.set_scroll_offset(900.0);
            show(&mut ta, 1.0);
            let anchor = ta.band.anchor;
            for (i, notch) in [-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, 1.0].iter().enumerate() {
                let r0 = ta.debug_raster_count();
                wheel(&mut ta, *notch);
                let got = show(&mut ta, 1.0);
                let what = format!("notch {i}, word wrap {wrap}");
                assert_eq!(ta.band.anchor, anchor, "{what}: inside the band");
                assert_eq!(ta.debug_raster_count(), r0, "{what}: a blit");
                assert_unbanded(&ta, &got, 1.0, &what);
            }
            // Out of the band: one full raster at the new anchor, then none.
            let (r0, s0) = (ta.debug_raster_count(), ta.debug_strip_raster_count());
            ta.set_scroll_offset(anchor + ta.band.over_bottom + 400.0);
            let got = show(&mut ta, 1.0);
            let what = format!("re-anchor, word wrap {wrap}");
            assert_ne!(ta.band.anchor, anchor, "{what}: re-anchored");
            assert_eq!(ta.debug_raster_count() - r0, 1, "{what}: one raster");
            assert_eq!(ta.debug_strip_raster_count(), s0, "{what}: a full one");
            assert_unbanded(&ta, &got, 1.0, &what);
            let r1 = ta.debug_raster_count();
            let got = show(&mut ta, 1.0);
            assert_eq!(ta.debug_raster_count(), r1, "{what}: then none");
            assert_unbanded(&ta, &got, 1.0, &format!("{what}, idle"));
        });
    }
}

/// LCD text on (strips need it), for the duration of `run`.
pub(super) fn with_lcd<T>(run: impl FnOnce() -> T) -> T {
    crate::font_settings::set_lcd_enabled(true);
    let out = run();
    crate::font_settings::clear_lcd_enabled_override();
    out
}

/// A frameless area with `padding` scrolled `scroll` px past a band
/// anchored at line 60, with the caret collapsed on line `caret_line`,
/// painted at `scale`.
fn scrolled_area(wrap: bool, padding: f64, scroll: f64, caret_line: usize, scale: f64) -> TextArea {
    let mut ta = frameless(wrap, padding, &tall_doc());
    show(&mut ta, scale);
    let pitch = ta.cached_line_h;
    ta.set_scroll_offset((60.0 * pitch).round());
    show(&mut ta, scale);
    ta.set_scroll_offset(ta.scroll_offset() + scroll);
    set_caret(&ta, line_start(caret_line) + 4);
    show(&mut ta, scale);
    ta
}

/// Each edit key on a frameless band, scrolled inside it or not, is one
/// strip repaint whose pixels equal the unbanded raster.
#[test]
fn edits_repaint_strips_that_match_the_unbanded_raster() {
    with_lcd(|| {
        for wrap in [true, false] {
            for scroll in [0.0, 23.0, -37.0] {
                stable_window(|| {
                    let mut ta = scrolled_area(wrap, 8.0, scroll, 66, 1.0);
                    for k in [Key::Char('x'), Key::Backspace, Key::Backspace, Key::Enter] {
                        let what = format!("{k:?}, word wrap {wrap}, scrolled {scroll}");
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
                        assert_unbanded(&ta, &got, 1.0, &what);
                    }
                });
            }
        }
    });
}

/// A focused frameless band: collapsed caret moves raster nothing and draw
/// the caret where the unbanded area does; a selection appearing, changing
/// and going repaints exactly.
#[test]
fn caret_moves_and_selections_match_the_unbanded_raster() {
    for wrap in [true, false] {
        let _clock = crate::clock::scoped_virtual(None);
        stable_window(|| {
            let mut ta = scrolled_area(wrap, 8.0, 23.0, 66, 1.0);
            ta.on_event(&Event::FocusGained);
            show(&mut ta, 1.0);
            let moves = [
                Key::ArrowRight,
                Key::ArrowDown,
                Key::End,
                Key::ArrowUp,
                Key::Home,
            ];
            for k in moves {
                let what = format!("{k:?}, word wrap {wrap}");
                let r0 = ta.debug_raster_count();
                key(&mut ta, k.clone());
                let got = show(&mut ta, 1.0);
                assert_eq!(ta.debug_raster_count(), r0, "{what}: rasters nothing");
                assert_unbanded(&ta, &got, 1.0, &what);
            }
            let shift = Modifiers {
                shift: true,
                ..Modifiers::default()
            };
            let steps = [
                (Key::ArrowRight, shift, "create"),
                (Key::ArrowDown, shift, "extend"),
                (Key::ArrowLeft, Modifiers::default(), "clear"),
            ];
            for (k, modifiers, name) in steps {
                let what = format!("selection {name}, word wrap {wrap}");
                let r0 = ta.debug_raster_count();
                ta.on_event(&Event::KeyDown { key: k, modifiers });
                let got = show(&mut ta, 1.0);
                assert!(ta.debug_raster_count() > r0, "{what}: repaints");
                assert_unbanded(&ta, &got, 1.0, &what);
            }
        });
    }
}

/// Without wrapping, a long line scrolls sideways: the band's columns stay
/// clipped to the padded inner width in its raster, as the unbanded
/// raster's do, so no horizontal blit clip is needed.
#[test]
fn a_sideways_scroll_without_wrapping_matches_the_unbanded_raster() {
    let doc: String = (0..200)
        .map(|i| format!("line {i} ").repeat(12))
        .collect::<Vec<_>>()
        .join("\n");
    stable_window(|| {
        let mut ta = frameless(false, 8.0, &doc);
        ta.set_scroll_offset(1000.0);
        show(&mut ta, 1.0);
        let first_shown = (ta.scroll_offset() / ta.cached_line_h).ceil() as usize + 2;
        let at: usize = doc.split('\n').take(first_shown).map(|l| l.len() + 1).sum();
        set_caret(&ta, at);
        key(&mut ta, Key::End);
        let got = show(&mut ta, 1.0);
        assert!(ta.h_offset > 0.0, "End scrolled sideways");
        assert!(ta.band.active, "still banded");
        assert_unbanded(&ta, &got, 1.0, "sideways scroll");
        sweep(&mut ta, 1.0, 1.0, "scrolled sideways");
    });
}

/// At a fractional device scale the band blit moves by whole physical
/// pixels: in-band scrolls whose distance from the anchor is a whole number
/// of physical pixels match the unbanded raster, and so do strips. A padding
/// of 5 puts both clip edges inside a physical row (6.25 and 368.75 at 1.25,
/// 7.5 and 442.5 at 1.5): the blit shows the rows the raster's clip touches.
#[test]
fn fractional_scales_match_the_unbanded_raster_on_whole_physical_pixels() {
    with_lcd(|| {
        for (scale, step) in [(1.25, 4.0), (1.5, 2.0)] {
            for (wrap, padding) in [(true, 8.0), (false, 8.0), (true, 5.0), (false, 5.0)] {
                let what = format!("scale {scale}, word wrap {wrap}, padding {padding}");
                stable_window(|| {
                    let mut ta = scrolled_area(wrap, padding, 0.0, 66, scale);
                    sweep(&mut ta, scale, step, &what);
                    ta.set_scroll_offset(ta.band.anchor + 2.0 * step);
                    show(&mut ta, scale);
                    for k in [Key::Char('x'), Key::Backspace, Key::Enter] {
                        let s0 = ta.debug_strip_raster_count();
                        key(&mut ta, k.clone());
                        let got = show(&mut ta, scale);
                        let what = format!("{what}, {k:?}");
                        assert_eq!(ta.debug_strip_raster_count() - s0, 1, "{what}: strip");
                        assert_unbanded(&ta, &got, scale, &what);
                    }
                });
            }
        }
    });
}
