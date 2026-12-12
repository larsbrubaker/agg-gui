//! Tests for the incremental word wrap (`wrap_cache.rs`): after any edit the
//! cached rows equal a wrap of the whole text from scratch, and a keystroke
//! in a large file wraps and shapes in proportion to the edited line, not the
//! file (counted, not timed, so the tests are deterministic), and the
//! unshaped fit check the wrap takes for short lines is sound.

use std::sync::Arc;

use super::wrap::{wrap_text_indexed, WrappedLine};
use super::wrap_cache::WrapUpdate;
use super::wrap_harness::TestWrap;
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::Widget;

fn font() -> Arc<Font> {
    Arc::new(crate::fonts::standard_ui_font())
}

/// Rows as comparable tuples.
fn rows(lines: &[WrappedLine]) -> Vec<(usize, usize, String, bool)> {
    lines
        .iter()
        .map(|l| (l.start, l.end, l.text.clone(), l.hard_break))
        .collect()
}

/// A small deterministic generator (64-bit LCG), so failures replay.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Pieces random edits insert: words, spaces, newlines, a long run with no
/// break, multi-byte characters, carriage returns, a ligature, a combining
/// accent and a ZWJ emoji sequence.
const PIECES: &[&str] = &[
    "a",
    " ",
    "\n",
    "\n\n",
    "word ",
    "longunbrokenidentifier_with_no_spaces_at_all",
    "é",
    "日本",
    "  indented line\n",
    "\t",
    "\r",
    "\r\n",
    "->",
    "e\u{301}",
    "\u{1F469}\u{200D}\u{1F4BB}",
];

/// Cascadia Code (a font the unshaped fit check trusts, so the edits run
/// through it) with an emoji fallback.
fn code_font() -> Arc<Font> {
    let emoji = Arc::new(
        Font::from_slice(include_bytes!(
            "../../../../demo/assets/NotoEmoji-Regular.ttf"
        ))
        .expect("emoji font"),
    );
    Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/CascadiaCode.ttf"))
            .expect("font")
            .with_fallback(emoji),
    )
}

/// A char boundary of `text` at or below `at`.
fn floor_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn check_random_edits(font: &Arc<Font>, max_width: f64, seed: u64) {
    let font = Arc::clone(font);
    let size = 14.0;
    let mut text = String::from(
        "fn main() {\n    let x = 1; // a comment that runs on and on past the edge\n}\n\nend",
    );
    let mut cache = TestWrap::default();
    cache.update(&font, &text, size, max_width);
    let mut rng = Lcg(seed);
    for step in 0..300 {
        let a = floor_boundary(&text, rng.below(text.len() + 1));
        let b = floor_boundary(&text, a + rng.below(12));
        let b = b.max(a);
        let piece = if rng.below(3) == 0 {
            ""
        } else {
            PIECES[rng.below(PIECES.len())]
        };
        let old = rows(&cache.rows());
        text.replace_range(a..b, piece);
        let (update, _) = cache.update(&font, &text, size, max_width);
        let fresh = wrap_text_indexed(&font, &text, size, max_width);
        assert_eq!(
            rows(&cache.rows()),
            rows(&fresh),
            "step {step}: replaced {a}..{b} with {piece:?} in {text:?}"
        );
        // The reported change range covers the whole-wrap diff's: the same
        // rows when the row count holds, and from no later a row when it
        // changes (comparing past the edited lines can find a few more rows
        // that happen to read the same; repainting them is harmless).
        if let WrapUpdate::Spliced(change) = update {
            let old_lines: Vec<WrappedLine> = old
                .into_iter()
                .map(|(start, end, text, hard_break)| WrappedLine {
                    start,
                    end,
                    text,
                    hard_break,
                    pens: Default::default(),
                })
                .collect();
            let whole = band::diff_line_range(&old_lines, &fresh);
            match (change, whole) {
                (Some((f, l, c)), Some((wf, wl, wc))) => {
                    assert_eq!(c, wc, "step {step}: row count change");
                    if c {
                        assert!(f <= wf, "step {step}: first row {f} after {wf}");
                    } else {
                        assert_eq!((f, l), (wf, wl), "step {step}: changed rows");
                    }
                }
                (x, y) => assert_eq!(x, y, "step {step}"),
            }
        }
    }
}

#[test]
fn incremental_wrap_matches_a_full_wrap_after_random_edits() {
    for font in [font(), code_font()] {
        for seed in [1, 2, 3, 42, 1234] {
            check_random_edits(&font, 120.0, seed);
            check_random_edits(&font, 400.0, seed);
            check_random_edits(&font, f64::INFINITY, seed);
        }
    }
}

#[test]
fn a_new_width_rewraps_from_scratch() {
    let font = font();
    let text = "alpha beta gamma delta epsilon zeta eta theta iota kappa";
    let mut cache = TestWrap::default();
    assert_eq!(
        cache.update(&font, text, 14.0, 500.0).0,
        WrapUpdate::Rebuilt
    );
    assert_eq!(
        cache.update(&font, text, 14.0, 500.0).0,
        WrapUpdate::Unchanged
    );
    assert_eq!(
        cache.update(&font, text, 14.0, 100.0).0,
        WrapUpdate::Rebuilt
    );
    assert_eq!(
        rows(&cache.rows()),
        rows(&wrap_text_indexed(&font, text, 14.0, 100.0))
    );
}

/// A 10k-line file, wrapped at 800 px, with every 10th line long enough to
/// wrap.
fn big_document() -> String {
    (0..10_000)
        .map(|i| {
            if i % 10 == 0 {
                format!("// {}", "a comment that keeps going on ".repeat(8))
            } else {
                format!("    let value_{i} = compute(alpha, beta);")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn type_key(area: &mut TextArea, key: Key) {
    area.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
}

/// A keystroke wraps the one edited source line and shapes a handful of
/// texts (the edited line and the caret's measure), however long the file.
/// Wrapping every growing prefix of every line, or re-wrapping the whole file
/// on each keystroke, shapes thousands of texts here.
#[test]
fn a_keystroke_wraps_and_shapes_only_the_edited_line() {
    let mut area = TextArea::new(font()).with_text(big_document());
    let size = Size::new(800.0, 600.0);
    area.layout(size);
    area.on_event(&Event::FocusGained);
    {
        let state = area.edit_state();
        let mut st = state.borrow_mut();
        let caret = st.text.find('\n').map_or(0, |i| i + 30);
        st.cursor = caret;
        st.anchor = caret;
    }
    area.layout(size);
    for key in [Key::Char('x'), Key::Enter, Key::Backspace, Key::Char('y')] {
        let wrapped_before = area.wrap_cache.paragraphs_wrapped;
        let shaped_before = crate::text::shaping_count();
        type_key(&mut area, key.clone());
        area.layout(size);
        let wrapped = area.wrap_cache.paragraphs_wrapped - wrapped_before;
        let shaped = crate::text::shaping_count() - shaped_before;
        assert!(
            wrapped <= 2,
            "{key:?}: {wrapped} source lines wrapped for one keystroke"
        );
        assert!(shaped <= 8, "{key:?}: {shaped} shapings for one keystroke");
    }
    let fresh = wrap_text_indexed(
        &area.font,
        &area.edit.borrow().text,
        area.font_size,
        area.wrap_width(area.inner_width()),
    );
    // Every line wrapped, as scrolling over the text wraps it.
    area.wrap_everything();
    assert_eq!(rows(&area.cached_lines()), rows(&fresh));
}

/// [`PenShaper::surely_fits`](crate::text::PenShaper::surely_fits) only
/// claims a fit the shaping confirms: for the monospaced code font it takes
/// the shortcut, and the proportional UI font, which kerns, never does.
#[test]
fn the_unshaped_fit_never_claims_a_line_that_shaping_overflows() {
    let cascadia = Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")).expect("font"),
    );
    let mut rng = Lcg(7);
    let alphabet =
        b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 ->=<!?*/:;.,(){}[]_|&'\"";
    for (font, expect_shortcut) in [(cascadia, true), (font(), false)] {
        let mut shortcuts = 0;
        crate::text::with_pen_shaper(&font, 13.0, |shaper| {
            let mut run = crate::text::PenRun::default();
            for _ in 0..400 {
                let len = 1 + rng.below(120);
                let text: String = (0..len)
                    .map(|_| alphabet[rng.below(alphabet.len())] as char)
                    .collect();
                let max_width = 50.0 + rng.below(900) as f64;
                if shaper.surely_fits(&text, max_width) {
                    shortcuts += 1;
                    shaper.pen_positions(&text, &mut run);
                    assert!(
                        run.x[text.len()] <= max_width,
                        "{text:?} is {} wide, over {max_width}",
                        run.x[text.len()]
                    );
                }
            }
        });
        assert_eq!(
            shortcuts > 0,
            expect_shortcut,
            "shortcut taken {shortcuts} times"
        );
    }
}

/// Binding a history (`restore_scroll`, `history.rs`) clamps the restored
/// sideways scroll of an unwrapped area to its widest line. With no sideways
/// scroll to restore that clamp is moot, so opening a large file unwrapped on a
/// history shapes the rows it paints, not every line of the file.
#[test]
fn opening_unwrapped_on_a_history_does_not_measure_every_line() {
    let text: String = (0..10_000)
        .map(|i| format!("line number {i} of the file\n"))
        .collect();
    let history = TextArea::new(font()).with_text(text).history();
    let mut area = TextArea::new(font())
        .with_word_wrap(false)
        .with_history(history);
    area.set_bounds(crate::geometry::Rect::new(0.0, 0.0, 400.0, 300.0));
    let before = crate::text::shaping_count();
    area.layout(Size::new(400.0, 300.0));
    let mut fb = crate::framebuffer::Framebuffer::new(400, 300);
    let mut ctx = crate::gfx_ctx::GfxCtx::new(&mut fb);
    crate::widget::paint_subtree(&mut area, &mut ctx);
    let shaped = crate::text::shaping_count() - before;
    assert!(shaped < 500, "{shaped} shapings to open 10k lines");
}

/// An area rebuilt on the same history takes over the rows of the one before
/// it (`layout_park.rs`) only if they were wrapped as it would wrap them: a
/// typography change in between (here the letter spacing, which widens every
/// line) wraps again from scratch.
#[test]
fn a_rebuild_after_a_typography_change_rewraps() {
    let text: String = (0..200)
        .map(|i| format!("line {i} has a few words that wrap at this width\n"))
        .collect();
    // One font for both areas, as an app holds it.
    let font = font();
    let history = TextArea::new(Arc::clone(&font))
        .with_text(text.clone())
        .history();
    let paint = |area: &mut TextArea| {
        area.set_bounds(crate::geometry::Rect::new(0.0, 0.0, 240.0, 300.0));
        area.layout(Size::new(240.0, 300.0));
        let mut fb = crate::framebuffer::Framebuffer::new(240, 300);
        let mut ctx = crate::gfx_ctx::GfxCtx::new(&mut fb);
        crate::widget::paint_subtree(area, &mut ctx);
    };
    let mut first = TextArea::new(Arc::clone(&font)).with_history(history.clone());
    paint(&mut first);
    // Every line wrapped, as scrolling over the text wraps it.
    first.wrap_everything();
    let before = rows(&first.cached_lines());
    drop(first);

    let spacing = crate::font_settings::current_interval();
    crate::font_settings::set_interval(0.15);
    let mut rebuilt = TextArea::new(font).with_history(history);
    paint(&mut rebuilt);
    let width = rebuilt.wrap_width(rebuilt.inner_width());
    let expected = rows(&wrap_text_indexed(
        &rebuilt.font,
        &text,
        rebuilt.font_size,
        width,
    ));
    rebuilt.wrap_everything();
    let got = rows(&rebuilt.cached_lines());
    crate::font_settings::set_interval(spacing);
    assert_ne!(
        expected, before,
        "setup: the wider spacing wraps differently"
    );
    assert_eq!(got, expected);
}

/// A long unbroken token breaks between glyph clusters, never inside one: a
/// row starting inside a cluster would be measured too narrow (the cluster's
/// advance counts at its first byte) and would split what is drawn as one
/// thing. The token mixes Cascadia's `->` ligature, a combining accent and a
/// ZWJ emoji sequence (from an emoji fallback).
#[test]
fn a_long_token_breaks_only_between_clusters() {
    let font = code_font();
    let token = "a->be\u{301}\u{1F469}\u{200D}\u{1F4BB}x".repeat(12);
    let size = 13.0;
    for width in (12..90).step_by(3).map(f64::from) {
        let rows = wrap_text_indexed(&font, &token, size, width);
        for row in &rows {
            let first = token[row.start..].chars().next();
            assert!(
                !matches!(first, Some('\u{301}' | '\u{200D}' | '\u{1F4BB}')),
                "at {width}: a row starts inside a cluster: {:?}",
                row.text
            );
            let shaped = crate::text::measure_advance(&font, &row.text, size);
            let one_cluster = row.text.chars().count() <= 1
                || ["e\u{301}", "\u{1F469}\u{200D}\u{1F4BB}"].contains(&row.text.as_str());
            assert!(
                shaped <= width + 1e-6 || one_cluster,
                "at {width}: {:?} is {shaped} wide",
                row.text
            );
        }
        assert_eq!(rows.last().map(|r| r.end), Some(token.len()));
    }
}
