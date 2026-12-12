//! A dirty-strip repaint (`band.rs`, `plan_dirty_strip`) that reaches the
//! bottom of the viewport, or the bottom of the over-scan band, must leave the
//! frame exactly as a full raster of the same text does: inside the text, in
//! the padding and in the frame's corners, at whole and fractional device
//! scales. The general strip-equals-full test
//! is `band_tests.rs`; this file pins the edges.

use std::sync::Arc;

use super::band_tests::stable_window;
use super::*;
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::widget::paint_subtree;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
const W: u32 = 400;
const H: u32 = 300;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

fn tall_doc() -> String {
    (0..200)
        .map(|i| format!("line number {i} with some content"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn editor(text: String) -> TextArea {
    TextArea::new(font()).with_font_size(13.0).with_text(text)
}

/// Lay out at the logical `W × H` and paint at `scale` device pixels per
/// logical pixel into `fb` (sized by [`device_fb`]).
fn layout_and_paint(ta: &mut TextArea, fb: &mut Framebuffer, scale: f64) {
    ta.layout(Size::new(W as f64, H as f64));
    let mut ctx = GfxCtx::new(fb);
    if scale != 1.0 {
        ctx.scale(scale, scale);
    }
    paint_subtree(ta, &mut ctx);
}

/// A framebuffer covering the logical `W × H` at `scale`.
fn device_fb(scale: f64) -> Framebuffer {
    Framebuffer::new(
        (W as f64 * scale).ceil() as u32,
        (H as f64 * scale).ceil() as u32,
    )
}

/// `(x, y)` of every pixel that differs, `y` counted from the framebuffer's
/// first row.
fn differing(a: &Framebuffer, b: &Framebuffer) -> Vec<(u32, u32)> {
    a.pixels()
        .chunks_exact(4)
        .zip(b.pixels().chunks_exact(4))
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| (i as u32 % a.width(), i as u32 / a.width()))
        .collect()
}

/// Insert `s` at byte `at` through the shared state, as an outside writer or
/// the timing tests do, with the caret after it.
fn insert_at(ta: &mut TextArea, at: usize, s: &str) {
    let mut st = ta.edit.borrow_mut();
    st.text.insert_str(at, s);
    st.cursor = at + s.len();
    st.anchor = st.cursor;
    st.note_text_change();
}

/// Edit the area at `at` after a first paint, paint the result through the
/// strip path into a fresh framebuffer, and paint a fresh area of the edited
/// text (caret in the same place) as the full-raster reference. Returns
/// whether the strip path ran and the differing pixels.
fn strip_against_full(
    at: impl Fn(&TextArea) -> usize,
    s: &str,
    offset: f64,
    scale: f64,
) -> (bool, Vec<(u32, u32)>) {
    edit_against_full(at, s, offset, scale, |_| {})
}

/// [`strip_against_full`], with `before_edit` run on the area after its last
/// paint before the edit (to break what the strip path relies on).
fn edit_against_full(
    at: impl Fn(&TextArea) -> usize,
    s: &str,
    offset: f64,
    scale: f64,
    before_edit: impl Fn(&mut TextArea),
) -> (bool, Vec<(u32, u32)>) {
    stable_window(|| {
        let mut a = editor(tall_doc());
        a.set_bounds(Rect::new(0.0, 0.0, W as f64, H as f64));
        layout_and_paint(&mut a, &mut device_fb(scale), scale);
        a.set_scroll_offset(offset);
        layout_and_paint(&mut a, &mut device_fb(scale), scale);
        let byte = at(&a);
        before_edit(&mut a);
        let strips = a.debug_strip_raster_count();
        insert_at(&mut a, byte, s);
        let mut fb_a = device_fb(scale);
        layout_and_paint(&mut a, &mut fb_a, scale);
        let did_strip = a.debug_strip_raster_count() == strips + 1;

        let mut b = editor(a.text());
        layout_and_paint(&mut b, &mut device_fb(scale), scale);
        b.set_scroll_offset(a.scroll_offset());
        {
            let mut st = b.edit.borrow_mut();
            st.cursor = byte + s.len();
            st.anchor = st.cursor;
        }
        let mut fb_b = device_fb(scale);
        layout_and_paint(&mut b, &mut fb_b, scale);
        (did_strip, differing(&fb_a, &fb_b))
    })
}

/// The row partly cut off by the bottom of the viewport.
fn bottom_visible_row(ta: &TextArea) -> usize {
    let rows = (ta.scroll_offset() + ta.inner_height()) / ta.cached_line_h;
    (rows.floor() as usize).min(ta.cached_lines().len() - 1)
}

#[test]
fn a_strip_edit_on_the_bottom_visible_row_matches_a_full_raster() {
    let (did_strip, diff) = strip_against_full(
        |ta| ta.cached_lines()[bottom_visible_row(ta)].start,
        "X",
        0.0,
        1.0,
    );
    assert!(did_strip, "setup: the edit takes the strip path");
    assert!(
        diff.is_empty(),
        "{} px differ, at {:?}",
        diff.len(),
        &diff[..diff.len().min(20)]
    );
}

#[test]
fn a_strip_that_reaches_the_band_bottom_matches_a_full_raster() {
    // A new line near the top shifts every row below it, so the strip runs to
    // the bottom of the band.
    let (did_strip, diff) = strip_against_full(|ta| ta.cached_lines()[2].start, "new\n", 0.0, 1.0);
    assert!(did_strip, "setup: the edit takes the strip path");
    assert!(
        diff.is_empty(),
        "{} px differ, at {:?}",
        diff.len(),
        &diff[..diff.len().min(20)]
    );
}

#[test]
fn a_strip_at_the_end_of_the_document_matches_a_full_raster() {
    // Scrolled to the end the band has no over-scan below, so the strip's
    // bottom is the viewport's.
    let (did_strip, diff) = strip_against_full(
        |ta| ta.cached_lines()[ta.cached_lines().len() - 1].start,
        "X",
        f64::MAX,
        1.0,
    );
    assert!(did_strip, "setup: the edit takes the strip path");
    assert!(
        diff.is_empty(),
        "{} px differ, at {:?}",
        diff.len(),
        &diff[..diff.len().min(20)]
    );
}

/// At a fractional device scale a logical strip edge falls inside a device
/// row: the rows the framework clears and copies and the rows the area
/// repaints must be the same ones, or a row is left cleared (a transparent
/// hairline) or painted twice.
#[test]
fn a_strip_matches_a_full_raster_at_fractional_device_scales() {
    for scale in [1.25, 1.5, 1.1] {
        for (at_row, s) in (0..6usize).flat_map(|r| [(r, "X"), (r, "new\n")]) {
            let (did_strip, diff) =
                strip_against_full(|ta| ta.cached_lines()[at_row].start, s, 0.0, scale);
            assert!(did_strip, "setup: the edit takes the strip path at {scale}");
            assert!(
                diff.is_empty(),
                "at {scale}, {s:?} on row {at_row}: {} px differ, at {:?}",
                diff.len(),
                &diff[..diff.len().min(20)]
            );
        }
    }
}

/// When the retained buffer can be reused but the published planes cannot
/// (here the alpha plane is gone), there is no strip to copy, so the edit
/// must repaint the whole band, not only its strip over what the buffer held
/// (with a line inserted, every row below it moved).
#[test]
fn an_edit_whose_planes_cannot_be_reused_repaints_everything() {
    let (did_strip, diff) = edit_against_full(
        |ta| ta.cached_lines()[2].start,
        "new\n",
        0.0,
        1.0,
        |ta| ta.cache.lcd_alpha = None,
    );
    assert!(!did_strip, "no strip without reusable planes");
    assert!(
        diff.is_empty(),
        "{} px differ, at {:?}",
        diff.len(),
        &diff[..diff.len().min(20)]
    );
}
