//! Tests for wrapping only what is seen (`lazy_wrap.rs`): a large text is
//! wrapped where it is shown and estimated elsewhere; the line at the top of
//! the view stays put while estimates above and in it are corrected; after
//! any run of edits and scrolls, scrolling over the whole text leaves the
//! rows a whole wrap makes; and Ctrl+End, PageDown, Go to Line and a scroll
//! to a line's first row land where they land over a text wrapped whole,
//! with the lines in view numbered right.

use std::sync::Arc;

use super::wrap::wrap_text_indexed;
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::{paint_subtree, Widget};

pub(super) const W: f64 = 300.0;
pub(super) const H: f64 = 200.0;

/// A proportional font: an average advance misjudges its lines' widths.
pub(super) fn ui_font() -> Arc<Font> {
    Arc::new(crate::fonts::standard_ui_font())
}

fn code_font() -> Arc<Font> {
    Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")).expect("font"),
    )
}

pub(super) fn area(font: Arc<Font>, text: String) -> TextArea {
    TextArea::new(font).with_font_size(14.0).with_text(text)
}

fn frame(ta: &mut TextArea) {
    ta.layout(Size::new(W, H));
    let mut fb = crate::framebuffer::Framebuffer::new(W as u32, H as u32);
    let mut ctx = crate::gfx_ctx::GfxCtx::new(&mut fb);
    paint_subtree(ta, &mut ctx);
}

pub(super) fn key(ta: &mut TextArea, k: Key, ctrl: bool) {
    ta.on_event(&Event::KeyDown {
        key: k,
        modifiers: Modifiers {
            ctrl,
            ..Modifiers::default()
        },
    });
}

/// Line `i` of a text whose widths an average advance misjudges: runs of
/// wide letters, runs of narrow ones, short lines, empty lines and a long
/// word with no space to break at.
fn misjudged_line(i: usize) -> String {
    match i % 7 {
        0 => "WMWM MWWM ".repeat(2 + i % 5),
        1 => "il li lil ".repeat(3 + i % 11),
        2 => String::new(),
        3 => format!("line {i}"),
        4 => "x".repeat(20 + i % 90),
        5 => "é ü ß ".repeat(4 + i % 9),
        _ => format!("{i} some words of an ordinary line, long enough to wrap twice"),
    }
}

pub(super) fn misjudged(lines: usize) -> String {
    (0..lines)
        .map(misjudged_line)
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn estimated(ta: &TextArea, lines: std::ops::Range<usize>) -> usize {
    ta.wrap_cache.index().estimated_lines(lines).len()
}

/// The source line holding byte `b` of `text`.
fn line_of_byte(text: &str, b: usize) -> usize {
    text.as_bytes()[..b].iter().filter(|&&c| c == b'\n').count()
}

/// The rows in view: from the row at the top to the last one shown.
pub(super) fn rows_in_view(ta: &TextArea) -> std::ops::Range<usize> {
    let h = ta.cached_line_h;
    let top = (ta.scroll_offset() / h).floor() as usize;
    let bottom = ((ta.scroll_offset() + ta.inner_height()) / h).ceil() as usize;
    top..bottom.min(ta.row_count())
}

/// Every row in view belongs to the line the index says it does, as a
/// gutter numbers it.
fn assert_view_numbered_right(ta: &TextArea, what: &str) {
    let text = ta.text();
    let index = ta.wrap_cache.index();
    let rows = ta.rows();
    for r in rows_in_view(ta) {
        let row = rows.get(r).expect("a row in view");
        assert_eq!(
            index.line_of_row(r),
            line_of_byte(&text, row.start),
            "{what}: row {r} numbered"
        );
    }
    let first = rows_in_view(ta).start;
    let lines = index.line_of_row(first)..index.line_of_row(rows_in_view(ta).end) + 1;
    drop((index, rows));
    assert_eq!(estimated(ta, lines), 0, "{what}: lines in view wrapped");
}

#[test]
fn opening_wraps_the_lines_in_view_and_estimates_the_rest() {
    let mut ta = area(ui_font(), misjudged(20_000));
    frame(&mut ta);
    let lines = ta.wrap_cache.index().line_count();
    let far = estimated(&ta, 0..lines);
    assert!(
        far > 10_000,
        "lines far from the view wait: {far} estimated"
    );
    assert_view_numbered_right(&ta, "open");
    // The view and a view and a half below it.
    let view = (ta.inner_height() / ta.cached_line_h).ceil() as usize;
    let last = ta.wrap_cache.index().line_of_row(view * 2);
    assert_eq!(
        estimated(&ta, 0..last + 1),
        0,
        "the view and its margin are wrapped"
    );
}

#[test]
fn monospaced_ascii_is_wrapped_exactly_from_the_start() {
    let text: String = (0..3_000)
        .map(|i| {
            format!(
                "2026-12-10 12:00:{:02} INFO [worker-{}] GET /api/items/{i} 200\n",
                i % 60,
                i % 16
            )
        })
        .collect();
    let mut ta = area(code_font(), text.clone());
    frame(&mut ta);
    assert_eq!(estimated(&ta, 0..usize::MAX), 0, "nothing estimated");
    let width = ta.wrap_width(ta.inner_width());
    let whole = wrap_text_indexed(&ta.font, &text, ta.font_size, width);
    assert_eq!(ta.row_count(), whole.len(), "the row count is exact");
}

#[test]
fn the_line_at_the_top_stays_when_estimates_above_and_in_it_resolve() {
    let mut ta = area(ui_font(), misjudged(6_000));
    frame(&mut ta);
    let h = ta.cached_line_h;
    let rows_before = ta.row_count();
    // Scroll to the middle and further, then back up a view at a time: each
    // layout wraps lines above the top row and in view.
    let mut corrected = false;
    for target in [rows_before / 2, rows_before * 3 / 4, rows_before / 3] {
        ta.set_scroll_offset(target as f64 * h + 3.0);
        for _ in 0..4 {
            let offset = ta.scroll_offset();
            let top = (offset / h).floor() as usize;
            let (line, in_line) = {
                let index = ta.wrap_cache.index();
                let line = index.line_of_row(top);
                (line, top - index.first_row_of_line(line))
            };
            let frac = offset - top as f64 * h;
            let count = ta.row_count();
            frame(&mut ta);
            corrected |= ta.row_count() != count;
            let now = (ta.scroll_offset() / h).floor() as usize;
            let index = ta.wrap_cache.index();
            assert_eq!(index.line_of_row(now), line, "the top line stays");
            let rows = index.first_row_of_line(line + 1) - index.first_row_of_line(line);
            assert_eq!(
                now - index.first_row_of_line(line),
                in_line.min(rows - 1),
                "the top row of the line stays"
            );
            // Within the pixel the offset is rounded to.
            assert!((ta.scroll_offset() - now as f64 * h - frac).abs() <= 1.0);
            drop(index);
            assert_view_numbered_right(&ta, "scrolled");
            ta.set_scroll_offset(ta.scroll_offset() - ta.inner_height() / 2.0);
        }
    }
    assert!(corrected, "setup: some estimate was corrected");
}

/// A small deterministic generator (64-bit LCG), so failures replay.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
}

fn floor(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Scroll from the top to the bottom a view at a time, as a reader would
/// (laid out, not painted: the layout wraps what comes into view).
fn scroll_over_everything(ta: &mut TextArea) {
    ta.set_scroll_offset(0.0);
    ta.layout(Size::new(W, H));
    for _ in 0..100_000 {
        let before = ta.scroll_offset();
        ta.set_scroll_offset(before + ta.inner_height());
        ta.layout(Size::new(W, H));
        if ta.scroll_offset() <= before {
            break;
        }
    }
}

#[test]
fn scrolled_over_after_edits_and_scrolls_the_rows_are_a_whole_wrap() {
    for seed in [3u64, 2026] {
        let mut rng = Lcg(seed);
        let mut ta = area(ui_font(), misjudged(1_500));
        frame(&mut ta);
        for _ in 0..40 {
            let len = ta.text().len();
            match rng.below(6) {
                0 => {
                    let h = ta.content_height();
                    ta.set_scroll_offset(rng.below(h as usize + 1) as f64);
                }
                1 => {
                    // A paste large enough to leave its lines estimated.
                    let at = floor(&ta.text(), rng.below(len + 1));
                    ta.move_cursor_to(at, false);
                    let first = rng.below(1000);
                    let paste: String = (first..first + 1_600)
                        .map(|i| misjudged_line(i) + "\n")
                        .collect();
                    ta.insert_str(&paste);
                }
                2 => {
                    let at = floor(&ta.text(), rng.below(len + 1));
                    let to = floor(&ta.text(), at + rng.below(400));
                    ta.set_selection(at, to);
                    ta.insert_str("");
                }
                3 => {
                    let at = floor(&ta.text(), rng.below(len + 1));
                    ta.move_cursor_to(at, false);
                    key(&mut ta, Key::Enter, false);
                }
                _ => {
                    let at = floor(&ta.text(), rng.below(len + 1));
                    ta.move_cursor_to(at, false);
                    for c in "typed é".chars() {
                        key(&mut ta, Key::Char(c), false);
                    }
                }
            }
            frame(&mut ta);
            assert_view_numbered_right(&ta, &format!("seed {seed}"));
        }
        scroll_over_everything(&mut ta);
        assert_eq!(estimated(&ta, 0..usize::MAX), 0, "seed {seed}: all wrapped");
        let text = ta.text();
        let width = ta.wrap_width(ta.inner_width());
        let whole = wrap_text_indexed(&ta.font, &text, ta.font_size, width);
        let got = ta.cached_lines();
        assert_eq!(got.len(), whole.len(), "seed {seed}: row count");
        for (i, (g, w)) in got.iter().zip(&whole).enumerate() {
            assert_eq!(
                (g.start, g.end, &g.text, g.hard_break),
                (w.start, w.end, &w.text, w.hard_break),
                "seed {seed}: row {i}"
            );
        }
    }
}

/// The same text twice: one area as opened, one with every line wrapped.
fn lazy_and_whole(lines: usize) -> (TextArea, TextArea) {
    let text = misjudged(lines);
    let mut lazy = area(ui_font(), text.clone());
    let mut whole = area(ui_font(), text);
    frame(&mut lazy);
    frame(&mut whole);
    whole.wrap_everything();
    frame(&mut whole);
    (lazy, whole)
}

#[test]
fn navigation_lands_where_it_lands_over_a_whole_wrap() {
    let (mut lazy, mut whole) = lazy_and_whole(8_000);
    assert!(estimated(&lazy, 0..usize::MAX) > 1_000, "setup: estimates");
    // PageDown from the start.
    for ta in [&mut lazy, &mut whole] {
        key(ta, Key::Home, true);
        frame(ta);
        for _ in 0..3 {
            key(ta, Key::PageDown, false);
            frame(ta);
        }
    }
    assert_eq!(
        lazy.edit.borrow().cursor,
        whole.edit.borrow().cursor,
        "PageDown"
    );
    assert_view_numbered_right(&lazy, "PageDown");
    // Ctrl+End: the caret's row in view.
    key(&mut lazy, Key::End, true);
    frame(&mut lazy);
    let text_len = lazy.text().len();
    assert_eq!(lazy.edit.borrow().cursor, text_len);
    let caret_row = lazy.rows().row_for_byte(text_len);
    assert!(
        rows_in_view(&lazy).contains(&caret_row),
        "Ctrl+End shows the caret"
    );
    assert_view_numbered_right(&lazy, "Ctrl+End");
    // Go to Line: the caret put at a line's start, far from the view.
    for line in [4_321usize, 777, 7_999] {
        let start = lazy.wrap_cache.index().line_start(line);
        lazy.move_cursor_to(start, false);
        frame(&mut lazy);
        let row = lazy.rows().row_for_byte(start);
        assert!(rows_in_view(&lazy).contains(&row), "Go to Line {line}");
        assert_eq!(lazy.wrap_cache.index().line_of_row(row), line);
        assert_view_numbered_right(&lazy, "Go to Line");
    }
    // A scroll to a line's first row shows that line at the top.
    for line in [6_000usize, 100, 3_333] {
        let row = lazy.wrap_cache.index().first_row_of_line(line);
        let h = lazy.cached_line_h;
        lazy.set_scroll_offset(row as f64 * h + h / 2.0);
        frame(&mut lazy);
        let top = rows_in_view(&lazy).start;
        assert_eq!(
            lazy.wrap_cache.index().line_of_row(top),
            line,
            "scroll to line {line}"
        );
        assert_view_numbered_right(&lazy, "scroll to a line");
    }
}

// ---- the height measured for a tight fit ---------------------------------------------

/// A large text (past the size measured exactly) of distinct lines a
/// proportional font would shape to wrap.
fn large_misjudged() -> String {
    let text = misjudged(6000);
    assert!(text.len() > super::widget_impl::EXACT_MEASURE_LIMIT);
    text
}

#[test]
fn a_large_text_measures_its_height_without_shaping_it() {
    let ta = area(ui_font(), large_misjudged());
    let before = crate::text::shaping_count();
    let height = ta.measure_min_height(W);
    // The one shaping allowed is the estimate's sample of the font.
    assert!(
        crate::text::shaping_count() - before <= 1,
        "measuring shaped {} pieces of the text",
        crate::text::shaping_count() - before
    );
    assert!(height > 6000.0 * ta.line_advance(), "every line has a row");
}

#[test]
fn a_large_text_wrapped_at_the_width_measures_its_rows() {
    let mut ta = area(ui_font(), large_misjudged());
    frame(&mut ta);
    let before = crate::text::shaping_count();
    let height = ta.measure_min_height(W);
    assert_eq!(crate::text::shaping_count(), before);
    let rows = ta.row_count() as f64;
    assert!((height - (rows * ta.line_advance() + ta.padding * 2.0)).abs() < 1e-9);
}

#[test]
fn a_small_text_measures_its_height_exactly() {
    let text = misjudged(40);
    let ta = area(ui_font(), text.clone());
    let exact = super::wrap::count_rows(&ta.font, &text, 14.0, W - ta.padding * 2.0);
    let height = ta.measure_min_height(W);
    assert!((height - (exact as f64 * ta.line_advance() + ta.padding * 2.0)).abs() < 1e-9);
}
