//! Keystroke-to-paint tests for [`TextArea`]'s dirty-line-strip repaint,
//! driven through the real `on_event` path an app uses.
//!
//! A key event edits the text and re-wraps it right away (to scroll the caret
//! into view, `scroll.rs`), so the changed line range is found at event time,
//! not in the next `layout`. These tests pin that the range survives to the
//! paint that consumes it (`band.rs`, `PendingRepaint`): a same-line-count
//! edit repaints only its strip, and whatever path a paint takes, its pixels
//! equal a fresh full repaint of the same state. The structural cases (a line
//! count change, a width change, a re-anchor or several edits between paints,
//! an external replacement of the text) must never leave stale pixels.
//!
//! The helpers and the epoch-churn guard ([`stable_window`]) are shared with
//! `band_tests.rs`; this file's priming, painting and reference helpers are
//! shared with `strip_stale_tests.rs`, which covers the other states a strip
//! meets (scrolled inside the band, a muted range, an event between layout
//! and paint), and with the other strip and scroll tests of the area.

use super::band_tests::{font, layout_and_paint, stable_window, tall_doc};
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::widget::{paint_subtree, Widget};

pub(super) const W: f64 = 400.0;
pub(super) const H: f64 = 300.0;

/// Byte offset of the start of line `line` in [`tall_doc`].
pub(super) fn line_start(line: usize) -> usize {
    tall_doc().split('\n').take(line).map(|l| l.len() + 1).sum()
}

pub(super) fn key(ta: &mut TextArea, k: Key) {
    ta.on_event(&Event::KeyDown {
        key: k,
        modifiers: Modifiers::default(),
    });
}

/// An area holding [`tall_doc`], laid out and painted once with the caret
/// collapsed at `caret`, so the band is active and the buffer is retained.
pub(super) fn primed(word_wrap: bool, caret: usize) -> TextArea {
    primed_with(word_wrap, caret, |ta| ta)
}

/// As [`primed`], with `build` adding options (a muted range, a highlighter)
/// before the first layout.
pub(super) fn primed_with(
    word_wrap: bool,
    caret: usize,
    build: impl FnOnce(TextArea) -> TextArea,
) -> TextArea {
    let mut ta = build(
        TextArea::new(font())
            .with_font_size(13.0)
            .with_word_wrap(word_wrap)
            .with_text(tall_doc()),
    );
    ta.layout(Size::new(W, H));
    set_caret(&ta, caret);
    let mut fb = Framebuffer::new(W as u32, H as u32);
    layout_and_paint(&mut ta, &mut fb, W, H);
    assert!(ta.band.active, "the band must be active for a strip edit");
    ta
}

pub(super) fn set_caret(ta: &TextArea, caret: usize) {
    let mut st = ta.edit.borrow_mut();
    st.cursor = caret;
    st.anchor = caret;
}

/// Lay out at `w` and paint onto a fresh framebuffer, so the pixels hold one
/// blit of the band buffer plus one overlay pass.
pub(super) fn paint_fresh(ta: &mut TextArea, w: f64) -> Vec<u8> {
    ta.layout(Size::new(w, H));
    paint_unlaid(ta, w)
}

/// Paint onto a fresh framebuffer without a layout first.
pub(super) fn paint_unlaid(ta: &mut TextArea, w: f64) -> Vec<u8> {
    paint_unlaid_at(ta, w, 1.0)
}

/// As [`paint_unlaid`], at device scale `scale`: the framebuffer holds
/// `scale` physical pixels per logical one and the CTM carries the scale, as
/// `App::paint` sets it up.
pub(super) fn paint_unlaid_at(ta: &mut TextArea, w: f64, scale: f64) -> Vec<u8> {
    let mut fb = Framebuffer::new((w * scale).round() as u32, (H * scale).round() as u32);
    let mut ctx = GfxCtx::new(&mut fb);
    if scale != 1.0 {
        ctx.scale(scale, scale);
    }
    paint_subtree(ta, &mut ctx);
    drop(ctx);
    fb.pixels().to_vec()
}

/// Pixels of a fresh area built from `a`'s text, caret and selection, muted range,
/// highlighter, frame, focus and hover (with the caret's blink start, so the
/// overlay draws the caret where `a`'s does), band and scroll offsets,
/// painted once at width `w`: necessarily a full repaint.
pub(super) fn fresh_reference(a: &TextArea, w: f64) -> Vec<u8> {
    fresh_reference_at(a, w, 1.0)
}

/// As [`fresh_reference`], painted at device scale `scale`. The font, font
/// size and line spacing are `a`'s too.
pub(super) fn fresh_reference_at(a: &TextArea, w: f64, scale: f64) -> Vec<u8> {
    let st = a.edit.borrow().clone();
    let mut b = TextArea::new(Arc::clone(&a.font))
        .with_font_size(a.font_size)
        .with_word_wrap(a.word_wrap)
        .with_text(st.text.clone());
    b.line_spacing = a.line_spacing;
    b.muted = a.muted.clone();
    b.highlighter = a.highlighter.clone();
    b.frame = a.frame;
    b.focused = a.focused;
    b.hovered = a.hovered;
    b.focus_time = a.focus_time;
    b.layout(Size::new(w, H));
    set_caret(&b, st.cursor);
    b.edit.borrow_mut().anchor = st.anchor;
    b.layout(Size::new(w, H));
    // Take `a`'s band and live offset (so the layout keeps the band), then
    // its exact live offsets (a layout would round the vertical one), and
    // paint.
    b.band = a.band;
    b.vbar.offset = a.vbar.offset;
    b.layout(Size::new(w, H));
    b.vbar.offset = a.vbar.offset;
    b.h_offset = a.h_offset;
    let pixels = paint_unlaid_at(&mut b, w, scale);
    assert!(
        b.band == a.band,
        "the reference band matches the edited area's"
    );
    assert_eq!(
        b.debug_strip_raster_count(),
        0,
        "the reference is a full repaint"
    );
    pixels
}

/// Panic with the first differing pixels unless `got == want`.
pub(super) fn assert_same_pixels(got: &[u8], want: &[u8], w: f64, what: &str) {
    let coords: Vec<(usize, usize)> = (0..got.len() / 4)
        .filter(|p| got[p * 4..p * 4 + 4] != want[p * 4..p * 4 + 4])
        .map(|p| (p % w as usize, p / w as usize))
        .collect();
    assert!(
        coords.is_empty(),
        "{what}: the repaint differs from a fresh full repaint in {} px, first at {:?}",
        coords.len(),
        &coords[..coords.len().min(20)]
    );
}

/// Prime an area, run `edit` on it, paint, and return (strip repaints during
/// the measured paint, its pixels, the fresh reference's pixels).
fn edit_and_paint(
    word_wrap: bool,
    caret: usize,
    edit: impl Fn(&mut TextArea),
) -> (u64, Vec<u8>, Vec<u8>) {
    stable_window(|| {
        let mut ta = primed(word_wrap, caret);
        let strips_before = ta.debug_strip_raster_count();
        edit(&mut ta);
        let got = paint_fresh(&mut ta, W);
        let strips = ta.debug_strip_raster_count() - strips_before;
        (strips, got, fresh_reference(&ta, W))
    })
}

#[test]
fn typed_character_repaints_only_its_strip() {
    for wrap in [true, false] {
        let (strips, got, want) = edit_and_paint(wrap, 5, |ta| key(ta, Key::Char('x')));
        assert_eq!(
            strips, 1,
            "word wrap {wrap}: a typed key repaints its strip"
        );
        assert_same_pixels(&got, &want, W, &format!("typed key, word wrap {wrap}"));
    }
}

#[test]
fn backspace_repaints_only_its_strip() {
    for wrap in [true, false] {
        let (strips, got, want) = edit_and_paint(wrap, 5, |ta| key(ta, Key::Backspace));
        assert_eq!(strips, 1, "word wrap {wrap}: Backspace repaints its strip");
        assert_same_pixels(&got, &want, W, &format!("Backspace, word wrap {wrap}"));
    }
}

#[test]
fn line_count_changes_repaint_correctly() {
    for wrap in [true, false] {
        // Enter splits line 0 in two: every line below moves down one row.
        // Both take the strip that runs to the band bottom.
        let (strips, got, want) = edit_and_paint(wrap, 5, |ta| key(ta, Key::Enter));
        assert_eq!(strips, 1, "word wrap {wrap}: Enter repaints a strip");
        assert_same_pixels(&got, &want, W, &format!("Enter, word wrap {wrap}"));
        // Backspace at the start of line 3 joins it onto line 2.
        let (strips, got, want) = edit_and_paint(wrap, line_start(3), |ta| key(ta, Key::Backspace));
        assert_eq!(strips, 1, "word wrap {wrap}: a line join repaints a strip");
        assert_same_pixels(&got, &want, W, &format!("line join, word wrap {wrap}"));
    }
}

/// A strip that runs to the band bottom (a line-count change) repaints the
/// rows of the frame's bottom corners, where the band buffer's outermost
/// columns show. The LCD filter leaves those columns partly covered, so the
/// strip rows must be repainted from zero, not composited over their old
/// pixels, to match a fresh raster.
#[test]
fn strip_repaint_reaching_the_corners_matches_a_full_repaint() {
    let (strips, got, want) = edit_and_paint(true, 5, |ta| key(ta, Key::Enter));
    assert_eq!(strips, 1, "Enter repaints a strip");
    assert_same_pixels(&got, &want, W, "Enter");
}

#[test]
fn two_edits_between_paints_repaint_both_lines() {
    for wrap in [true, false] {
        let (strips, got, want) = edit_and_paint(wrap, 5, |ta| {
            key(ta, Key::Char('x'));
            for _ in 0..4 {
                key(ta, Key::ArrowDown);
            }
            key(ta, Key::Char('y'));
        });
        assert_eq!(
            strips, 1,
            "word wrap {wrap}: the merged edits are one strip"
        );
        assert_same_pixels(&got, &want, W, &format!("two edits, word wrap {wrap}"));
    }
}

#[test]
fn edit_then_width_change_repaints_everything() {
    let w2 = W - 60.0;
    let (strips, got, want) = stable_window(|| {
        let mut ta = primed(true, 5);
        let strips_before = ta.debug_strip_raster_count();
        key(&mut ta, Key::Char('x'));
        let got = paint_fresh(&mut ta, w2);
        let strips = ta.debug_strip_raster_count() - strips_before;
        (strips, got, fresh_reference(&ta, w2))
    });
    assert_eq!(
        strips, 0,
        "a width change after an edit repaints the whole band"
    );
    assert_same_pixels(&got, &want, w2, "edit then width change");
}

#[test]
fn edit_after_an_unpainted_reanchor_repaints_everything() {
    // A layout re-anchors the band (the caret jumps far down) but no paint
    // follows; the next edit's strip alone would leave the whole band showing
    // the old anchor's lines. Both anchors are mid-document, so the band keeps
    // its size and the framework would grant the retained buffer.
    let (strips, got, want) = stable_window(|| {
        let mut ta = primed(true, line_start(100) + 5);
        let extents = (ta.band.over_top, ta.band.over_bottom);
        let strips_before = ta.debug_strip_raster_count();
        set_caret(&ta, line_start(150) + 5);
        ta.layout(Size::new(W, H));
        assert_eq!(
            (ta.band.over_top, ta.band.over_bottom),
            extents,
            "the re-anchored band has the primed band's size"
        );
        key(&mut ta, Key::Char('x'));
        let got = paint_fresh(&mut ta, W);
        let strips = ta.debug_strip_raster_count() - strips_before;
        (strips, got, fresh_reference(&ta, W))
    });
    assert_same_pixels(&got, &want, W, "edit after an unpainted re-anchor");
    assert_eq!(strips, 0, "an unpainted re-anchor forces a full repaint");
}

#[test]
fn external_replacement_through_the_shared_state_repaints_correctly() {
    for wrap in [true, false] {
        // One line replaced in place, then the whole text replaced.
        let (_, got, want) = edit_and_paint(wrap, 5, |ta| {
            let state = ta.edit_state();
            let mut st = state.borrow_mut();
            let at = line_start(2);
            st.text.replace_range(at..at + 4, "LINE two");
            st.note_text_change();
        });
        assert_same_pixels(&got, &want, W, &format!("line replaced, word wrap {wrap}"));
        let (_, got, want) = edit_and_paint(wrap, 5, |ta| {
            let state = ta.edit_state();
            let mut st = state.borrow_mut();
            st.text = tall_doc().replace("line", "row");
            st.note_text_change();
        });
        assert_same_pixels(&got, &want, W, &format!("text replaced, word wrap {wrap}"));
    }
}
