//! `Label::with_left_to_right`: every line is drawn from left to right in the
//! order its characters are written, whatever it starts with, and a line that
//! runs that way anyway is drawn exactly as without the option.
//!
//! The order is read from the glyphs: what a line shapes to under the hints
//! the label drew it with, against the glyph of each of its characters.

use std::sync::Arc;

use super::paint_recorder::PaintRecorder;
use crate::text::{
    measure_advance_with, shape_glyphs_with, EllipsisMode, Font, TextDirection, TextScript,
    TextShapeHints,
};
use crate::widget::{paint_subtree, Widget};
use crate::widgets::{Label, LabelAlign};
use crate::{Color, Framebuffer, GfxCtx, Rect, Size};

const SIZE: f64 = 14.0;

/// A line that starts with a Hebrew letter.
const HEBREW_FIRST: &str = "\u{5D0} rm -rf abc";

fn face() -> Arc<Font> {
    let bytes = include_bytes!("../../../demo/assets/Arial-Regular.ttf");
    Arc::new(Font::from_slice(bytes).expect("font"))
}

fn label(text: &str) -> Label {
    Label::new(text, face()).with_font_size(SIZE)
}

/// A line drawn: its text, its x and the hints it was drawn under.
type Line = (String, f64, TextShapeHints);

/// Lay `label` out in `width` and paint it.
fn drawn(label: &mut Label, width: f64) -> Vec<Line> {
    let used = label.layout(Size::new(width, 1.0e6));
    label.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    let mut ctx = PaintRecorder::with_real_fonts();
    label.paint(&mut ctx);
    let mut hinted = ctx.text_hints.into_iter().peekable();
    let lines = ctx.texts.into_iter().map(|(text, x, _)| {
        let hints = hinted.next_if(|(t, _)| *t == text).map(|(_, h)| h);
        (text, x, hints.unwrap_or_default())
    });
    lines.collect()
}

/// The glyphs of `line` from left to right.
fn glyphs((text, _, hints): &Line) -> Vec<u16> {
    let shaped = shape_glyphs_with(&face(), text, SIZE, hints);
    shaped.iter().map(|g| g.glyph_id).collect()
}

/// The glyph of each character of `text`, in order.
fn in_written_order(text: &str) -> Vec<u16> {
    let font = face();
    let glyph = |c| font.with_ttf_face(|f| f.glyph_index(c).map_or(0, |g| g.0));
    text.chars().map(glyph).collect()
}

#[test]
fn a_line_that_starts_right_to_left_is_drawn_in_written_order() {
    for text in [
        HEBREW_FIRST,
        "\u{5E9}\u{5DC}\u{5D5}\u{5DD}/etc (x) [17] --all=1",
        "\u{627}\u{644} C:\\dir\\a.txt",
        "12 -> \u{5D0} rm",
        "abc \u{5E9}\u{5DC}\u{5D5}\u{5DD} 42 def",
        // No left-to-right letter at all.
        "\u{5E9}\u{5DC}\u{5D5}\u{5DD} (42)",
        "\u{627}\u{644}\u{633}",
    ] {
        let want = in_written_order(text);
        assert!(!want.contains(&0), "setup: the face has every glyph");
        let lines = drawn(&mut label(text).with_left_to_right(true), 1000.0);
        assert_eq!(lines.len(), 1);
        assert_eq!(glyphs(&lines[0]), want, "{text:?}");
        assert_eq!(lines[0].0, text);
    }
}

#[test]
fn without_the_option_the_first_letter_sets_the_direction() {
    let lines = drawn(&mut label(HEBREW_FIRST), 1000.0);
    assert!(lines[0].2.is_default());
    let mut backwards = in_written_order(HEBREW_FIRST);
    backwards.reverse();
    assert_eq!(glyphs(&lines[0]), backwards);
}

#[test]
fn directional_marks_in_the_text_do_not_turn_it() {
    // An override and an embedding: drawn as nothing, turning nothing.
    let text = "\u{202E}abc\u{202C} \u{5D0}\u{202B} rm";
    let line = &drawn(&mut label(text).with_left_to_right(true), 1000.0)[0];
    let blank = in_written_order(" ")[0];
    let ink = |ids: Vec<u16>| ids.into_iter().filter(|g| *g != blank).collect::<Vec<_>>();
    assert_eq!(ink(glyphs(line)), in_written_order("abc\u{5D0}rm"));
}

#[test]
fn the_hints_take_the_first_left_to_right_script() {
    let of = TextShapeHints::left_to_right;
    let ltr = |script| TextShapeHints::new(Some(script), Some(TextDirection::LeftToRight));
    // Text that runs left to right keeps the hints of no option.
    for text in [
        "",
        "12 -> {}",
        "rm \u{5D0}",
        "\u{416} \u{5D0} a",
        "\u{65E5} \u{627}",
    ] {
        assert!(of(text).is_default(), "{text:?}");
    }
    assert_eq!(of(HEBREW_FIRST), ltr(TextScript::LATIN));
    assert_eq!(of("\u{5D0}\u{416}a"), ltr(TextScript::CYRILLIC));
    assert_eq!(of("\u{5D0} \u{627}\u{3A9}"), ltr(TextScript::GREEK));
    assert_eq!(of("\u{5D0} 1"), ltr(TextScript::from_iso15924(*b"Zyyy")));
    // Past many right-to-left letters.
    let long = format!("{}\u{65E5}", "\u{5D0}\u{627}\u{301}".repeat(200));
    assert_eq!(of(&long), ltr(TextScript::HAN));
}

/// The pixels of `label` painted through its cached bitmap.
fn pixels(label: &mut Label, width: f64) -> Vec<u8> {
    let used = label.layout(Size::new(width, 1.0e6));
    label.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    let mut fb = Framebuffer::new(240, 80);
    let mut ctx = GfxCtx::new(&mut fb);
    ctx.clear(Color::white());
    paint_subtree(label, &mut ctx);
    drop(ctx);
    fb.pixels().to_vec()
}

#[test]
fn a_line_that_runs_left_to_right_anyway_is_the_same_pixels() {
    for text in [
        "AVA To (rm -rf) \u{5D0}\u{5D1}",
        "\u{41F}\u{440}\u{438} 17",
        "-> 12",
    ] {
        for wrap in [false, true] {
            let mut plain = label(text).with_wrap(wrap);
            let mut fixed = label(text).with_wrap(wrap).with_left_to_right(true);
            assert_eq!(pixels(&mut plain, 70.0), pixels(&mut fixed, 70.0));
        }
    }
}

#[test]
fn turning_the_option_on_repaints_a_cached_label() {
    for wrap in [false, true] {
        let mut l = label(HEBREW_FIRST).with_wrap(wrap);
        assert!(!l.is_left_to_right());
        let before = pixels(&mut l, 200.0);
        l.set_left_to_right(true);
        let after = pixels(&mut l, 200.0);
        assert_ne!(before, after);
        let mut fresh = label(HEBREW_FIRST).with_wrap(wrap).with_left_to_right(true);
        assert_eq!(after, pixels(&mut fresh, 200.0));
        l.set_left_to_right(false);
        assert_eq!(pixels(&mut l, 200.0), before);
    }
}

#[test]
fn every_wrapped_line_runs_left_to_right_and_keeps_the_alignment() {
    let text = "cp \u{5D0}\u{5D1} /srv/data \u{5D2}\u{5D3} /AVA/To/some/long/path/\u{5D4}\u{5D5}/file.txt\n\u{627} -v";
    for breaking in [false, true] {
        for align in [LabelAlign::Left, LabelAlign::Center, LabelAlign::Right] {
            for width in [61.0, 75.0, 110.0, 400.0] {
                let mut l = label(text)
                    .with_wrap(true)
                    .with_break_long_words(breaking)
                    .with_left_to_right(true)
                    .with_align(align);
                let measured = l.measure_min_height(width);
                let lines = drawn(&mut l, width);
                assert_eq!(l.bounds().height, measured);
                assert_eq!(measured, lines.len() as f64 * SIZE * 1.5);
                let all: String = lines.iter().map(|l| l.0.as_str()).collect();
                let squeeze = |s: &str| s.split_whitespace().collect::<String>();
                assert_eq!(squeeze(&all), squeeze(text));
                for line in &lines {
                    assert_eq!(glyphs(line), in_written_order(&line.0), "{line:?}");
                    let w = measure_advance_with(&face(), &line.0, SIZE, &line.2);
                    assert!(!breaking || w <= width, "{line:?} is {w} wide in {width}");
                    match align {
                        LabelAlign::Left => assert_eq!(line.1, 0.0),
                        LabelAlign::Center => assert!((line.1 - (width - w) * 0.5).abs() < 1e-9),
                        LabelAlign::Right => assert!((line.1 - (width - w)).abs() < 1e-9),
                    }
                }
            }
        }
    }
}

#[test]
fn a_shortened_line_runs_left_to_right() {
    for mode in [EllipsisMode::End, EllipsisMode::Middle] {
        let mut l = label("\u{5D0}/srv/data/AVA/To/file.txt")
            .with_left_to_right(true)
            .with_ellipsis_mode(mode);
        let lines = drawn(&mut l, 90.0);
        assert!(l.ellipsis_active());
        assert_eq!(l.shown_text(), lines[0].0);
        assert!(lines[0].0.starts_with("\u{5D0}/s"), "{lines:?}");
        assert_eq!(glyphs(&lines[0]), in_written_order(&lines[0].0));
    }
}

#[test]
fn a_label_laid_out_before_is_measured_and_wrapped_again() {
    // Arabic letters join when they run right to left and stand alone when
    // they do not, so the widths and the breaks differ.
    let text = "\u{628}\u{633}\u{644}\u{627}\u{645} \u{62D}\u{62C}\u{645} /srv/data ".repeat(4);
    let lay_out = |l: &mut Label, width| (drawn(l, width), l.bounds());
    for (wrap, breaking) in [(false, false), (true, false), (true, true)] {
        let build = |on| {
            label(&text)
                .with_wrap(wrap)
                .with_break_long_words(breaking)
                .with_left_to_right(on)
        };
        for width in [70.0, 113.0, 2000.0] {
            let mut turned = build(false);
            let off = lay_out(&mut turned, width);
            turned.set_left_to_right(true);
            let on = lay_out(&mut turned, width);
            assert_ne!(on, off);
            assert_eq!(on, lay_out(&mut build(true), width));
            turned.set_left_to_right(false);
            assert_eq!(lay_out(&mut turned, width), off);
        }
    }
}

#[test]
fn a_line_is_measured_as_it_is_drawn_not_as_its_paragraph_is() {
    // Alone, this line is shaped as Thai, where the vowel sign is two glyphs;
    // in the paragraph, as Latin, it is one.
    let signs = "\u{E33}".repeat(60);
    let text = format!("\u{5D0} x {signs}");
    let of = |hints| measure_advance_with(&face(), &signs, SIZE, &hints);
    assert!(
        of(TextShapeHints::left_to_right(&signs)) > of(TextShapeHints::left_to_right(&text)) + 1.0,
        "setup"
    );
    let mut l = label(&text)
        .with_wrap(true)
        .with_break_long_words(true)
        .with_left_to_right(true);
    for width in [60.0, 90.0, 151.0] {
        for (line, _, hints) in drawn(&mut l, width) {
            let w = measure_advance_with(&face(), &line, SIZE, &hints);
            assert!(w <= width, "{line:?} is {w} wide in {width}");
        }
    }
}
