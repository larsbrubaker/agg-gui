//! Which glyph a font's fallbacks draw for a character the font lacks: that
//! character's own, also where it is shaped as one thing with the character
//! before it (a mark on its letter, the parts of an emoji sequence).

use std::sync::Arc;

use super::{flatten_glyph_at_origin, shape_glyphs, shape_glyphs_with, Font, TextShapeHints};

const MONO: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");
const ARIAL: &[u8] = include_bytes!("../../../demo/assets/Arial-Regular.ttf");
const THAI: &[u8] = include_bytes!("../../../demo/assets/Tahoma-Regular.ttf");
const EMOJI: &[u8] = include_bytes!("../../../demo/assets/NotoEmoji-Regular.ttf");

fn face(bytes: &[u8]) -> Font {
    Font::from_slice(bytes).expect("font")
}

/// `first` with `then` as its fallback.
fn stack(first: &[u8], then: &[u8]) -> Font {
    face(first).with_fallback(Arc::new(face(then)))
}

fn glyph(font: &Font, c: char) -> u16 {
    font.with_ttf_face(|f| f.glyph_index(c).map_or(0, |g| g.0))
}

/// A glyph drawn: whether a fallback draws it, and its id.
type Drawn = (bool, u16);

fn drawn(font: &Font, text: &str) -> Vec<Drawn> {
    let glyphs = shape_glyphs(font, text, 14.0);
    glyphs
        .iter()
        .map(|g| (g.fallback_font.is_some(), g.glyph_id))
        .collect()
}

/// The glyphs of [`drawn`] that leave ink.
fn ink(font: &Font, text: &str) -> Vec<Drawn> {
    let glyphs = shape_glyphs(font, text, 14.0);
    let inked = glyphs.iter().filter(|g| {
        let face = g.fallback_font.as_deref().unwrap_or(font);
        flatten_glyph_at_origin(face, g.glyph_id, 14.0).is_some()
    });
    inked
        .map(|g| (g.fallback_font.is_some(), g.glyph_id))
        .collect()
}

/// What draws `c` by itself: the font, its fallback, or the missing glyph.
fn own(font: &Font, c: char) -> Drawn {
    match (glyph(font, c), font.fallback.as_deref()) {
        (0, Some(fallback)) if glyph(fallback, c) != 0 => (true, glyph(fallback, c)),
        (id, _) => (false, id),
    }
}

/// The combining marks of Latin, Cyrillic, Hebrew, Arabic and symbols, but
/// for those shaping draws as other marks or as nothing (U+0340 to U+0344,
/// U+034F).
fn marks() -> impl Iterator<Item = char> {
    let blocks = [
        0x300..=0x33F,
        0x345..=0x34E,
        0x350..=0x36F,
        0x483..=0x489,
        0x591..=0x5BD,
        0x64B..=0x65F,
        0x20D0..=0x20F0,
    ];
    blocks.into_iter().flatten().filter_map(char::from_u32)
}

#[test]
fn a_mark_the_font_lacks_is_drawn_as_itself() {
    for font in [stack(MONO, ARIAL), stack(ARIAL, MONO), stack(MONO, EMOJI)] {
        let lacked = || marks().filter(|&c| glyph(&font, c) == 0);
        assert!(lacked().count() > 10, "setup");
        for mark in lacked() {
            for letter in ['m', '1'] {
                let mut want = [own(&font, letter), own(&font, mark)];
                let mut got = drawn(&font, &format!("{letter}{mark}"));
                // A digit with a Hebrew or Arabic mark runs right to left.
                want.sort();
                got.sort();
                assert_eq!(got, want, "{mark:?}");
            }
        }
    }
}

#[test]
fn each_of_several_lacked_characters_of_a_cluster_is_drawn_once() {
    let font = stack(MONO, EMOJI);
    let (man, woman, girl) = ('\u{1F468}', '\u{1F469}', '\u{1F467}');
    let want = [man, woman, girl].map(|c| own(&font, c));
    assert!(want.iter().all(|(fallback, _)| *fallback), "setup");
    let family = format!("{man}\u{200D}{woman}\u{200D}{girl}");
    assert_eq!(ink(&font, &family), want);
    let hand = ['\u{1F44D}', '\u{1F3FD}'];
    let want = hand.map(|c| own(&font, c));
    assert_eq!(ink(&font, &String::from_iter(hand)), want);
}

#[test]
fn a_thai_vowel_sign_drawn_in_two_parts_is_drawn_once() {
    let font = stack(ARIAL, THAI);
    // KO KAI, MAI THO, SARA AM: the sign's circle goes under the tone mark.
    let want = ['\u{E01}', '\u{E4D}', '\u{E49}', '\u{E32}'].map(|c| own(&font, c));
    assert!(want.iter().all(|(fallback, _)| *fallback), "setup");
    assert_eq!(drawn(&font, "\u{E01}\u{E49}\u{E33}"), want);
    assert_eq!(drawn(&font, "\u{E33}"), [want[1], want[3]]);
}

#[test]
fn a_lacked_mark_in_right_to_left_text_is_drawn_as_itself() {
    // Glyphs come out last character first.
    let font = stack(ARIAL, EMOJI);
    let mark = '\u{20E3}';
    assert!(glyph(&font, mark) == 0 && own(&font, mark).0, "setup");
    let text = format!("\u{5D0}{mark}\u{5D1}");
    let want = ['\u{5D1}', mark, '\u{5D0}'].map(|c| own(&font, c));
    let mut got = drawn(&font, &text);
    // A mark keeps its place after its letter in some shapers.
    if got[1] != want[1] {
        got.swap(1, 2);
    }
    assert_eq!(got, want);
}

#[test]
fn text_without_marks_is_drawn_character_by_character_as_before() {
    let font = stack(MONO, EMOJI);
    for text in [
        "ls -l /srv",
        "\u{1F600}a\u{1F680} \u{1F600}",
        "\u{65E5}\u{1F600}x",
    ] {
        let want: Vec<Drawn> = text.chars().map(|c| own(&font, c)).collect();
        // The code font swaps some glyphs for others of its own.
        let same = |(got, want): (&Drawn, &Drawn)| got.0 == want.0 && (got == want || !got.0);
        let got = drawn(&font, text);
        assert_eq!(got.len(), want.len());
        assert!(got.iter().zip(&want).all(same), "{text:?}");
    }
}

#[test]
fn hints_change_no_fallback() {
    let font = stack(MONO, EMOJI);
    let text = "\u{1F468}\u{200D}\u{1F469}";
    let plain = shape_glyphs(&font, text, 14.0);
    let hinted = shape_glyphs_with(&font, text, 14.0, &TextShapeHints::of_text(text));
    let ids = |glyphs: &[super::ShapedGlyph]| {
        let ids: Vec<u16> = glyphs.iter().map(|g| g.glyph_id).collect();
        ids
    };
    assert_eq!(ids(&plain), ids(&hinted));
}
