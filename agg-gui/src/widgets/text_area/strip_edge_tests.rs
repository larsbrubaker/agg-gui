//! A dirty-strip repaint (`band.rs`, `plan_dirty_strip`) that reaches the
//! bottom of the viewport, or the bottom of the over-scan band, must leave the
//! frame exactly as a full raster of the same text does: inside the text, in
//! the padding and in the frame's corners. The general strip-equals-full test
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

fn layout_and_paint(ta: &mut TextArea, fb: &mut Framebuffer) {
    ta.layout(Size::new(W as f64, H as f64));
    let mut ctx = GfxCtx::new(fb);
    paint_subtree(ta, &mut ctx);
}

/// `(x, y)` of every pixel that differs, `y` counted from the framebuffer's
/// first row.
fn differing(a: &Framebuffer, b: &Framebuffer) -> Vec<(u32, u32)> {
    a.pixels()
        .chunks_exact(4)
        .zip(b.pixels().chunks_exact(4))
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| (i as u32 % W, i as u32 / W))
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
) -> (bool, Vec<(u32, u32)>) {
    stable_window(|| {
        let mut a = editor(tall_doc());
        a.set_bounds(Rect::new(0.0, 0.0, W as f64, H as f64));
        layout_and_paint(&mut a, &mut Framebuffer::new(W, H));
        a.set_scroll_offset(offset);
        layout_and_paint(&mut a, &mut Framebuffer::new(W, H));
        let byte = at(&a);
        let strips = a.debug_strip_raster_count();
        insert_at(&mut a, byte, s);
        let mut fb_a = Framebuffer::new(W, H);
        layout_and_paint(&mut a, &mut fb_a);
        let did_strip = a.debug_strip_raster_count() == strips + 1;

        let mut b = editor(a.text());
        layout_and_paint(&mut b, &mut Framebuffer::new(W, H));
        b.set_scroll_offset(a.scroll_offset());
        {
            let mut st = b.edit.borrow_mut();
            st.cursor = byte + s.len();
            st.anchor = st.cursor;
        }
        let mut fb_b = Framebuffer::new(W, H);
        layout_and_paint(&mut b, &mut fb_b);
        (did_strip, differing(&fb_a, &fb_b))
    })
}

/// The row partly cut off by the bottom of the viewport.
fn bottom_visible_row(ta: &TextArea) -> usize {
    let rows = (ta.scroll_offset() + ta.inner_height()) / ta.cached_line_h;
    (rows.floor() as usize).min(ta.cached_lines.len() - 1)
}

#[test]
fn a_strip_edit_on_the_bottom_visible_row_matches_a_full_raster() {
    let (did_strip, diff) =
        strip_against_full(|ta| ta.cached_lines[bottom_visible_row(ta)].start, "X", 0.0);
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
    let (did_strip, diff) = strip_against_full(|ta| ta.cached_lines[2].start, "new\n", 0.0);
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
        |ta| ta.cached_lines[ta.cached_lines.len() - 1].start,
        "X",
        f64::MAX,
    );
    assert!(did_strip, "setup: the edit takes the strip path");
    assert!(
        diff.is_empty(),
        "{} px differ, at {:?}",
        diff.len(),
        &diff[..diff.len().min(20)]
    );
}
