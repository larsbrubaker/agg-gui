//! Stale-pixel tests for [`TextArea`]'s dirty-line-strip repaint (`band.rs`)
//! where the strip's extent is tested hardest: line spacings tight enough that
//! glyph ink reaches several line cells past its own (a script face with tall
//! swashes, an emoji fallback), a fractional device scale (strip rows rounded
//! out to physical rows), a sequence of strip and full repaints into the same
//! retained buffer, strips at the band's top row and the document's end, and
//! stacked combining marks (GPOS offsets past the face's bounding box) under
//! LCD text, whose ink fills its coverage mask up to the mask's edge.
//!
//! As in `edit_strip_tests.rs` and `strip_stale_tests.rs`, every case compares
//! pixel for pixel against a fresh area painted once in the same state, and
//! asserts which path (strip or full repaint) the paint took, so a strip that
//! is silently disabled or silently enabled fails too.

use super::band_tests::{font, stable_window, tall_doc};
use super::edit_strip_tests::{
    assert_same_pixels, fresh_reference_at, key, paint_unlaid_at, set_caret, H, W,
};
use super::*;
use crate::event::Key;
use crate::text::Font;

const PACIFICO: &[u8] = include_bytes!("../../../../demo/assets/Pacifico.ttf");
const NOTO_EMOJI: &[u8] = include_bytes!("../../../../demo/assets/NotoEmoji-Regular.ttf");
const QUESTRIAL: &[u8] = include_bytes!("../../../../demo/assets/Questrial.ttf");
const COURGETTE: &[u8] = include_bytes!("../../../../demo/assets/Courgette.ttf");
const TAHOMA: &[u8] = include_bytes!("../../../../demo/assets/Tahoma-Regular.ttf");

fn pacifico() -> Arc<Font> {
    Arc::new(Font::from_slice(PACIFICO).expect("Pacifico"))
}

/// Cascadia Code with the Noto Emoji fallback, whose glyphs reach further
/// above and below the baseline than the primary's.
fn cascadia_with_emoji() -> Arc<Font> {
    let emoji = Arc::new(Font::from_slice(NOTO_EMOJI).expect("Noto Emoji"));
    let cascadia = Arc::into_inner(font()).expect("a fresh font");
    Arc::new(cascadia.with_fallback(emoji))
}

/// [`tall_doc`] with an emoji on every line.
fn emoji_doc() -> String {
    tall_doc().replace("some", "\u{1F600} some \u{2728}")
}

/// Byte offset of the start of line `line` in `doc`.
fn start_of(doc: &str, line: usize) -> usize {
    doc.split('\n').take(line).map(|l| l.len() + 1).sum()
}

/// Lay out at `w` and paint at device scale `scale`.
fn paint_at(ta: &mut TextArea, scale: f64) -> Vec<u8> {
    ta.layout(Size::new(W, H));
    paint_unlaid_at(ta, W, scale)
}

/// An area of `font` at 13 px holding `doc`, laid out and painted once at
/// `scale` with the caret collapsed at `caret`.
fn primed_area(
    font: Arc<Font>,
    doc: &str,
    spacing: Option<f64>,
    wrap: bool,
    caret: usize,
    scale: f64,
) -> TextArea {
    let mut ta = TextArea::new(font)
        .with_font_size(13.0)
        .with_word_wrap(wrap)
        .with_text(doc);
    if let Some(spacing) = spacing {
        ta = ta.with_line_spacing(spacing);
    }
    ta.layout(Size::new(W, H));
    set_caret(&ta, caret);
    paint_at(&mut ta, scale);
    assert!(ta.band.active, "the band must be active for a strip edit");
    ta
}

/// Run `edit`, paint at `scale`, and assert the pixels equal a fresh full
/// repaint and the paint took `strips` strip repaints (0: a full repaint).
fn check_step(
    ta: &mut TextArea,
    scale: f64,
    strips: u64,
    what: &str,
    edit: impl Fn(&mut TextArea),
) {
    let before = ta.debug_strip_raster_count();
    edit(ta);
    let got = paint_at(ta, scale);
    let taken = ta.debug_strip_raster_count() - before;
    let want = fresh_reference_at(ta, W, scale);
    let row = (W * scale).round();
    assert_same_pixels(&got, &want, row, what);
    assert_eq!(taken, strips, "{what}: strip repaints");
}

/// One key on line 20 of `doc` at `spacing`, in both wrap modes, compared
/// with a fresh full repaint. Typing and deleting a character keep the line
/// count, so they take the strip; Enter changes it and takes the strip that
/// runs to the band bottom.
fn one_key_at_spacing(font: impl Fn() -> Arc<Font>, doc: &str, spacing: f64, name: &str) {
    for wrap in [true, false] {
        for (k, label) in [
            (Key::Char('x'), "typed key"),
            (Key::Backspace, "Backspace"),
            (Key::Enter, "Enter"),
        ] {
            let what = format!("{name}, spacing {spacing}, {label}, word wrap {wrap}");
            stable_window(|| {
                let mut ta =
                    primed_area(font(), doc, Some(spacing), wrap, start_of(doc, 20) + 5, 1.0);
                check_step(&mut ta, 1.0, 1, &what, |ta| key(ta, k.clone()));
            });
        }
    }
}

#[test]
fn tight_line_spacing_with_a_tall_script_face_matches_a_full_repaint() {
    for spacing in [1.35, 0.5, 0.4, 0.25] {
        one_key_at_spacing(pacifico, &tall_doc(), spacing, "Pacifico");
    }
}

#[test]
fn tight_line_spacing_with_an_emoji_fallback_matches_a_full_repaint() {
    for spacing in [1.35, 0.4, 0.25] {
        one_key_at_spacing(cascadia_with_emoji, &emoji_doc(), spacing, "emoji fallback");
    }
}

#[test]
fn strip_repaint_at_a_fractional_device_scale_matches_a_full_repaint() {
    for scale in [1.25, 1.5] {
        for wrap in [true, false] {
            let doc = tall_doc();
            let what = |e: &str| format!("{e}, scale {scale}, word wrap {wrap}");
            stable_window(|| {
                let mut ta = primed_area(font(), &doc, None, wrap, start_of(&doc, 7) + 5, scale);
                check_step(&mut ta, scale, 1, &what("typed key"), |ta| {
                    key(ta, Key::Char('x'))
                });
                check_step(&mut ta, scale, 1, &what("Backspace"), |ta| {
                    key(ta, Key::Backspace)
                });
                check_step(&mut ta, scale, 1, &what("Enter"), |ta| key(ta, Key::Enter));
            });
        }
    }
}

/// Strip and full repaints alternate into the same retained buffer; each
/// paint must equal a fresh one.
#[test]
fn a_sequence_of_strip_and_full_repaints_matches_a_full_repaint_each_time() {
    for wrap in [true, false] {
        let doc = tall_doc();
        let what = |e: &str| format!("{e}, word wrap {wrap}");
        stable_window(|| {
            let mut ta = primed_area(font(), &doc, None, wrap, start_of(&doc, 6) + 5, 1.0);
            check_step(&mut ta, 1.0, 1, &what("first strip"), |ta| {
                key(ta, Key::Char('a'))
            });
            check_step(&mut ta, 1.0, 1, &what("second strip"), |ta| {
                key(ta, Key::Char('b'))
            });
            check_step(&mut ta, 1.0, 0, &what("caret move"), |ta| {
                set_caret(ta, start_of(&doc, 9) + 2);
            });
            check_step(&mut ta, 1.0, 1, &what("strip after the caret move"), |ta| {
                key(ta, Key::Char('c'));
            });
            let anchor = ta.band.anchor;
            check_step(&mut ta, 1.0, 0, &what("scroll re-anchor"), |ta| {
                set_caret(ta, doc.len());
                ta.set_scroll_offset(ta.max_scroll_y());
            });
            assert_ne!(
                ta.band.anchor,
                anchor,
                "{}: the band re-anchored",
                what("scroll")
            );
            check_step(&mut ta, 1.0, 1, &what("strip after the re-anchor"), |ta| {
                key(ta, Key::Char('d'));
            });
        });
    }
}

#[test]
fn strip_repaint_at_the_band_top_and_the_document_end_matches_a_full_repaint() {
    for wrap in [true, false] {
        let doc = tall_doc();
        let what = |e: &str| format!("{e}, word wrap {wrap}");
        stable_window(|| {
            // Mid-document, then the caret on the band's top line.
            let mut ta = primed_area(font(), &doc, None, wrap, start_of(&doc, 100) + 5, 1.0);
            let band_top = ta.band.anchor - ta.band.over_top;
            let top_line = (band_top / ta.cached_line_h).ceil() as usize;
            check_step(&mut ta, 1.0, 0, &what("caret to the band top"), |ta| {
                set_caret(ta, start_of(&doc, top_line) + 2);
            });
            check_step(&mut ta, 1.0, 1, &what("typed key at the band top"), |ta| {
                key(ta, Key::Char('x'));
            });
            // The last line of the document.
            check_step(&mut ta, 1.0, 0, &what("caret to the end"), |ta| {
                set_caret(ta, doc.len());
            });
            check_step(&mut ta, 1.0, 1, &what("typed key at the end"), |ta| {
                key(ta, Key::Char('x'));
            });
            // A new last line grows the scroll range past the band, which
            // re-anchors: a full repaint. Deleting it shrinks the range below
            // the anchor: a full repaint again.
            check_step(&mut ta, 1.0, 0, &what("Enter at the end"), |ta| {
                key(ta, Key::Enter)
            });
            check_step(&mut ta, 1.0, 0, &what("Backspace at the end"), |ta| {
                key(ta, Key::Backspace);
            });
            check_step(&mut ta, 1.0, 1, &what("Backspace on the last line"), |ta| {
                key(ta, Key::Backspace);
            });
        });
    }
}

/// A 300-line document whose line `i` is `line(i)`.
fn doc_of(line: impl Fn(usize) -> String) -> String {
    (0..300).map(line).collect::<Vec<_>>().join("\n")
}

/// Plain lines with `text` as line 22.
fn plain_doc_with(text: &str) -> String {
    doc_of(|i| match i {
        22 => text.to_string(),
        _ => format!("plain line {i}"),
    })
}

/// Lines cycling through stacked acutes, stacked dots below, Thai and
/// Arabic, so the lines around an edit carry marks too.
fn marks_doc() -> String {
    let acutes = format!(
        "Z {}",
        "a\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}".repeat(3)
    );
    let below = format!(
        "U {}",
        "a\u{0323}\u{0323}\u{0323}\u{0323}\u{0323}\u{0323}\u{0323}\u{0323}".repeat(3)
    );
    doc_of(|i| match i % 5 {
        0 => acutes.clone(),
        1 => below.clone(),
        2 => THAI.to_string(),
        3 => ARABIC.to_string(),
        _ => format!("plain line {i}"),
    })
}

const THAI: &str = "xก็่้๊ ปั้ ฎุ ญู";
const ARABIC: &str = "بِّسْمِ ٱللَّٰهِ";

/// LCD text on, for the duration of `run`, then the default again.
fn with_lcd(run: impl FnOnce()) {
    crate::font_settings::set_lcd_enabled(true);
    run();
    crate::font_settings::clear_lcd_enabled_override();
}

/// Each key of `keys` with the caret at byte `col` of line 22 of `doc`, with
/// a layout and paint after every key, in both wrap modes, each paint a strip
/// compared with a fresh full repaint.
fn marks_case(
    font: &Arc<Font>,
    spacing: Option<f64>,
    doc: &str,
    col: usize,
    keys: &[Key],
    name: &str,
) {
    for wrap in [true, false] {
        stable_window(|| {
            let caret = start_of(doc, 22) + col;
            let mut ta = primed_area(Arc::clone(font), doc, spacing, wrap, caret, 1.0);
            for (i, k) in keys.iter().enumerate() {
                let what = format!("{name}, spacing {spacing:?}, word wrap {wrap}, key {i}");
                check_step(&mut ta, 1.0, 1, &what, |ta| key(ta, k.clone()));
            }
        });
    }
}

/// 'a' then eight combining acutes, typed one at a time.
fn stacked_acutes() -> Vec<Key> {
    let mut keys = vec![Key::Char('a')];
    keys.extend(std::iter::repeat_n(Key::Char('\u{0301}'), 8));
    keys
}

/// Stacked combining marks reach past the face's bounding box and fill the
/// LCD coverage mask to its edge: the strip must cover the whole mask.
#[test]
fn stacked_marks_under_lcd_text_match_a_full_repaint() {
    with_lcd(|| {
        for (bytes, name) in [(QUESTRIAL, "Questrial"), (COURGETTE, "Courgette")] {
            let font = Arc::new(Font::from_slice(bytes).expect("font"));
            let acutes = format!("{name} acutes");
            marks_case(
                &font,
                None,
                &plain_doc_with("q  q"),
                2,
                &stacked_acutes(),
                &acutes,
            );
            let thai = plain_doc_with(THAI);
            let bksp = [Key::Backspace];
            marks_case(
                &font,
                None,
                &thai,
                1 + 3 * 5,
                &bksp,
                &format!("{name} Thai, mid-line"),
            );
            marks_case(
                &font,
                None,
                &thai,
                THAI.len(),
                &bksp,
                &format!("{name} Thai, line end"),
            );
            let arabic = plain_doc_with(ARABIC);
            let col = "بِّ".len();
            marks_case(&font, None, &arabic, col, &bksp, &format!("{name} Arabic"));
            let col = ARABIC
                .char_indices()
                .nth(6)
                .map_or(ARABIC.len(), |(b, _)| b);
            marks_case(
                &font,
                None,
                &arabic,
                col,
                &bksp,
                &format!("{name} Arabic, char 6"),
            );
        }
        // Marks on the lines around the edit at a tight spacing.
        let tahoma = Arc::new(Font::from_slice(TAHOMA).expect("Tahoma"));
        let col = THAI.char_indices().nth(3).map_or(THAI.len(), |(b, _)| b);
        marks_case(
            &tahoma,
            Some(0.25),
            &marks_doc(),
            col,
            &stacked_acutes(),
            "Tahoma acutes",
        );
    });
}

/// At a spacing tight enough that a line's ink reaches many more rows than
/// the two of slack a raster's row range (`rows_near_clip`) adds around its
/// clip, the strip still draws every line whose ink reaches its rows: lines
/// of stacked marks above and below the edit rise and drop into the strip
/// from far outside it.
#[test]
fn ink_reaching_the_strip_from_many_rows_away_matches_a_full_repaint() {
    with_lcd(|| {
        let tahoma = Arc::new(Font::from_slice(TAHOMA).expect("Tahoma"));
        let col = THAI.char_indices().nth(3).map_or(THAI.len(), |(b, _)| b);
        for spacing in [0.1, 0.15] {
            marks_case(
                &tahoma,
                Some(spacing),
                &marks_doc(),
                col,
                &[Key::Char('x'), Key::Backspace],
                "Tahoma marks, far ink",
            );
        }
    });
}
