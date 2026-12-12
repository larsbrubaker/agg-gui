//! Tests for [`TextShapeHints`] (`shape_hints.rs`) and the hinted shaping
//! entry points: the hints of a text are those rustybuzz takes for the whole
//! of it, default hints shape exactly as the unhinted calls do, and hints
//! reach the shaper, the shape cache and every software `DrawCtx` text path.
//!
//! Pacifico shapes a text starting in Hangul unlike the same text under the
//! Latin shaper (rustybuzz's Hangul shaper leaves contextual alternates off),
//! so it shows the hints taking effect with a bundled font.

use std::sync::Arc;

use super::*;
use crate::lcd_coverage::LcdBuffer;
use crate::lcd_gfx_ctx::LcdGfxCtx;
use crate::{Color, DrawCtx, Framebuffer, GfxCtx};

const PACIFICO: &[u8] = include_bytes!("../../../demo/assets/Pacifico.ttf");

/// Text Pacifico shapes differently under the Hangul and the Latin shaper.
const HANGUL_FIRST: &str = "\u{D55C}\u{AE00} -> fi";

fn pacifico() -> Arc<Font> {
    Arc::new(Font::from_slice(PACIFICO).expect("Pacifico"))
}

fn latin() -> TextShapeHints {
    TextShapeHints::new(Some(TextScript::LATIN), Some(TextDirection::LeftToRight))
}

#[test]
fn the_hints_of_a_text_are_its_first_letters_script_and_direction() {
    let of = TextShapeHints::of_text_decided;
    let ltr = Some(TextDirection::LeftToRight);
    let rtl = Some(TextDirection::RightToLeft);
    assert_eq!(
        of("-> abc"),
        (TextShapeHints::new(Some(TextScript::LATIN), ltr), Some(3))
    );
    assert_eq!(of("12 \u{3A9}mega").0.script, Some(TextScript::GREEK));
    assert_eq!(of("\u{416}a").0.script, Some(TextScript::CYRILLIC));
    assert_eq!(of("(\u{65E5}\u{672C})").0.script, Some(TextScript::HAN));
    assert_eq!(of("\u{D55C} a").0.script, Some(TextScript::HANGUL));
    assert_eq!(
        of("1 \u{5E9}\u{5DC}\u{5D5}\u{5DD} abc"),
        (TextShapeHints::new(Some(TextScript::HEBREW), rtl), Some(2))
    );
    assert_eq!(of("\u{627}\u{644}").0.direction, rtl);
    // No letter at all: no script, left to right.
    assert_eq!(of("12 -> {}"), (TextShapeHints::new(None, ltr), None));
    assert_eq!(of(""), (TextShapeHints::new(None, ltr), None));
    // Past chunks of characters of no script of their own (arrows, combining
    // marks), the letter that decides is still found, at its byte.
    let lead = "\u{2192}\u{301}".repeat(100);
    let text = format!("{lead}\u{416}x");
    assert_eq!(
        of(&text),
        (
            TextShapeHints::new(Some(TextScript::CYRILLIC), ltr),
            Some(lead.len())
        )
    );
    assert_eq!(TextShapeHints::of_text(&text), of(&text).0);
}

#[test]
fn default_hints_shape_exactly_as_the_unhinted_calls() {
    let font = pacifico();
    let none = TextShapeHints::default();
    assert!(none.is_default() && !latin().is_default());
    for text in [
        HANGUL_FIRST,
        "Hello -> fi",
        "",
        "\u{5E9}\u{5DC}\u{5D5}\u{5DD}",
    ] {
        let a = measure_advance(&font, text, 20.0);
        let b = measure_advance_with(&font, text, 20.0, &none);
        assert_eq!(a.to_bits(), b.to_bits(), "{text:?}");
        let ids = |g: Vec<ShapedGlyph>| g.iter().map(|g| g.glyph_id).collect::<Vec<_>>();
        assert_eq!(
            ids(shape_glyphs(&font, text, 20.0)),
            ids(shape_glyphs_with(&font, text, 20.0, &none))
        );
    }
}

#[test]
fn hints_reach_the_shaper_and_the_cache_keeps_them_apart() {
    let font = pacifico();
    let guessed = measure_advance(&font, HANGUL_FIRST, 20.0);
    let hinted = measure_advance_with(&font, HANGUL_FIRST, 20.0, &latin());
    assert_ne!(
        guessed, hinted,
        "setup: the Latin shaper shapes it otherwise"
    );
    // Hinting it Hangul is what it takes for itself.
    let own = TextShapeHints::of_text(HANGUL_FIRST);
    assert_eq!(
        measure_advance_with(&font, HANGUL_FIRST, 20.0, &own),
        guessed
    );
    // Cached either way, neither serves the other.
    assert_eq!(measure_advance(&font, HANGUL_FIRST, 20.0), guessed);
    assert_eq!(
        measure_advance_with(&font, HANGUL_FIRST, 20.0, &latin()),
        hinted
    );
    // The pen shaper takes them too, and the recorder sees what it took.
    let ((), seen) = record_pen_hints(|| {
        with_pen_shaper(&font, 20.0, |s| {
            assert_eq!(s.advance_with(HANGUL_FIRST, &latin()), hinted);
            assert_eq!(s.advance(HANGUL_FIRST), guessed);
            let mut run = PenRun::default();
            s.pen_positions_with(HANGUL_FIRST, &latin(), &mut run);
            assert_eq!(run.x[HANGUL_FIRST.len()], hinted);
        })
    });
    let text = HANGUL_FIRST.to_owned();
    let none = TextShapeHints::default();
    assert_eq!(
        seen,
        vec![
            (text.clone(), latin()),
            (text.clone(), none),
            (text, latin())
        ]
    );
    let metrics = measure_text_metrics_with(&font, HANGUL_FIRST, 20.0, &latin());
    assert_eq!(metrics.width, hinted);
}

/// Pixels of `text` drawn by `GfxCtx` (outline fill, and with `lcd` the
/// coverage-mask path) with `hints`, or through `fill_text` for `None`.
fn gfx_pixels(lcd: bool, hints: Option<TextShapeHints>) -> Vec<u8> {
    let mut fb = Framebuffer::new(160, 40);
    {
        let mut ctx = GfxCtx::new(&mut fb);
        ctx.set_lcd_mode(lcd);
        ctx.clear(Color::white());
        ctx.set_fill_color(Color::black());
        ctx.set_font(pacifico());
        ctx.set_font_size(20.0);
        match hints {
            Some(h) => DrawCtx::fill_text_with(&mut ctx, HANGUL_FIRST, 4.0, 12.0, &h),
            None => DrawCtx::fill_text(&mut ctx, HANGUL_FIRST, 4.0, 12.0),
        }
        let want =
            measure_advance_with(&pacifico(), HANGUL_FIRST, 20.0, &hints.unwrap_or_default());
        let got = DrawCtx::measure_text_with(&ctx, HANGUL_FIRST, &hints.unwrap_or_default());
        assert_eq!(got.map(|m| m.width), Some(want));
    }
    fb.pixels().to_vec()
}

/// [`gfx_pixels`] for `LcdGfxCtx`.
fn lcd_pixels(hints: Option<TextShapeHints>) -> Vec<u8> {
    let mut buf = LcdBuffer::new(160, 40);
    {
        let mut ctx = LcdGfxCtx::new(&mut buf);
        ctx.clear(Color::white());
        ctx.set_fill_color(Color::black());
        ctx.set_font(pacifico());
        ctx.set_font_size(20.0);
        match hints {
            Some(h) => ctx.fill_text_with(HANGUL_FIRST, 4.0, 12.0, &h),
            None => ctx.fill_text(HANGUL_FIRST, 4.0, 12.0),
        }
    }
    buf.color_plane().to_vec()
}

#[test]
fn the_software_contexts_draw_with_the_hints() {
    for lcd in [false, true] {
        let plain = gfx_pixels(lcd, None);
        assert_eq!(
            plain,
            gfx_pixels(lcd, Some(TextShapeHints::default())),
            "lcd {lcd}"
        );
        assert_ne!(plain, gfx_pixels(lcd, Some(latin())), "lcd {lcd}");
    }
    let plain = lcd_pixels(None);
    assert_eq!(plain, lcd_pixels(Some(TextShapeHints::default())));
    assert_ne!(plain, lcd_pixels(Some(latin())));
}
