//! Tests for re-wrapping a long line from its edit (`wrap_resume.rs`): after
//! random edits of long lines (with spaces, without any, multi-byte text,
//! tabs, combining accents and emoji sequences, in a monospaced code font, a
//! kerned proportional font and the UI font) the cached rows equal a wrap of
//! the whole text, and a keystroke inside a long line re-makes a few rows.

use std::sync::Arc;

use super::wrap::{wrap_text_indexed, WrappedLine};
use super::wrap_cache::{WrapCache, WrapUpdate};
use super::wrap_resume::LONG_PARAGRAPH;
use super::*;
use crate::widgets::text_field_core::floor_char_boundary;

fn rows(lines: &[WrappedLine]) -> Vec<(usize, usize, String, bool)> {
    lines
        .iter()
        .map(|l| (l.start, l.end, l.text.clone(), l.hard_break))
        .collect()
}

/// A deterministic generator (64-bit LCG), so failures replay.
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

/// Pieces long lines are made of and edits insert.
const PIECES: &[&str] = &[
    "a",
    " ",
    "word ",
    "{\"id\":12,\"name\":\"item\"},",
    "longunbrokenidentifier_with_no_spaces_at_all",
    "é",
    "日本語",
    "\t",
    "  ",
    "->",
    "AV",
    "To",
    "e\u{301}",
    "\u{1F469}\u{200D}\u{1F4BB}",
    "שלום עולם ",
    "مرحبا بالعالم",
];

/// Right-to-left pieces: a line holding one is wrapped whole
/// ([`shapes_by_window`](super::row_pens::shapes_by_window)).
const RTL_PIECES: &[&str] = &["שלום עולם ", "مرحبا بالعالم"];

/// [`PIECES`] without the right-to-left ones, for lines that re-wrap from
/// their edits.
fn ltr_pieces() -> Vec<&'static str> {
    PIECES
        .iter()
        .copied()
        .filter(|p| !RTL_PIECES.contains(p))
        .collect()
}

fn emoji() -> Arc<Font> {
    Arc::new(
        Font::from_slice(include_bytes!(
            "../../../../demo/assets/NotoEmoji-Regular.ttf"
        ))
        .expect("emoji font"),
    )
}

fn fonts() -> Vec<(&'static str, Arc<Font>)> {
    let with_emoji = |bytes: &'static [u8]| {
        Arc::new(
            Font::from_slice(bytes)
                .expect("font")
                .with_fallback(emoji()),
        )
    };
    vec![
        (
            "cascadia",
            with_emoji(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")),
        ),
        (
            "liberation",
            with_emoji(include_bytes!(
                "../../../../demo/assets/LiberationSans-Regular.ttf"
            )),
        ),
        ("ui", Arc::new(crate::fonts::standard_ui_font())),
    ]
}

/// A line of at least `bytes` bytes from `pieces`, chosen at random.
fn long_line(rng: &mut Lcg, bytes: usize, pieces: &[&str]) -> String {
    let mut line = String::new();
    while line.len() < bytes {
        line.push_str(pieces[rng.below(pieces.len())]);
    }
    line
}

fn floor_boundary(text: &str, at: usize) -> usize {
    floor_char_boundary(text, at)
}

fn check_long_line_edits(name: &str, font: &Arc<Font>, max_width: f64, seed: u64) {
    check_long_line_edits_at(name, font, 14.0, max_width, seed);
}

fn check_long_line_edits_at(name: &str, font: &Arc<Font>, size: f64, max_width: f64, seed: u64) {
    let mut rng = Lcg(seed);
    // A short line, a long line of everything, a long line with no
    // spaces, a long line of multi-byte text, and a short last line.
    let no_spaces: Vec<&str> = PIECES
        .iter()
        .copied()
        .filter(|p| !p.contains([' ', '\t']))
        .collect();
    let ltr = ltr_pieces();
    let mut text = format!(
        "short\n{}\n{}\n{}\n{}\nend",
        long_line(&mut rng, LONG_PARAGRAPH + 3000, PIECES),
        long_line(&mut rng, LONG_PARAGRAPH + 2000, &ltr),
        long_line(&mut rng, LONG_PARAGRAPH + 1000, &no_spaces),
        long_line(
            &mut rng,
            LONG_PARAGRAPH + 500,
            &["日本語 ", "é", "e\u{301}x ", "AV To "]
        ),
    );
    let mut cache = WrapCache::default();
    let mut cached = Vec::new();
    cache.update(font, &text, size, max_width, &mut cached);
    for step in 0..60 {
        // Edit inside a long line: a few bytes replaced by a piece or
        // nothing, now and then a newline that splits it.
        let a = floor_boundary(&text, 6 + rng.below(text.len() - 10));
        let b = floor_boundary(&text, a + rng.below(6)).max(a);
        let piece = match rng.below(12) {
            0 => "\n",
            1..=3 => "",
            _ => ltr[rng.below(ltr.len())],
        };
        text.replace_range(a..b, piece);
        let (update, _) = cache.update(font, &text, size, max_width, &mut cached);
        assert_ne!(update, WrapUpdate::Rebuilt, "{name} step {step}");
        let fresh = wrap_text_indexed(font, &text, size, max_width);
        assert_eq!(
            rows(&cached),
            rows(&fresh),
            "{name} at {max_width} px, seed {seed}, step {step}: replaced {a}..{b} with {piece:?}"
        );
    }
    assert!(
        cache.rows_resumed > 0,
        "{name}: the edits went through the resumed path"
    );
}

/// At a size whose scale is not a power of two (a 1.1 zoom of 14 px), pen
/// differences are not exact; the re-wrap from an edit must still make the
/// rows a whole wrap makes.
#[test]
fn rewrapping_at_a_non_dyadic_size_matches_a_full_wrap() {
    for (name, font) in fonts() {
        for width in [90.0, 400.0] {
            check_long_line_edits_at(name, &font, 14.0 * 1.1, width, 29);
        }
    }
}

/// A long line holding right-to-left text is wrapped whole after its edits
/// (its windows would be shaped right to left alone), as a full wrap makes it.
#[test]
fn a_long_line_with_right_to_left_text_wraps_as_a_full_wrap() {
    for (name, font) in fonts() {
        let mut rng = Lcg(41);
        let mut text = long_line(&mut rng, LONG_PARAGRAPH + 2000, PIECES);
        text.push_str(RTL_PIECES[0]);
        let mut cache = WrapCache::default();
        let mut cached = Vec::new();
        cache.update(&font, &text, 14.0, 300.0, &mut cached);
        for step in 0..10 {
            let at = floor_char_boundary(&text, 100 + rng.below(text.len() - 200));
            text.insert_str(at, PIECES[rng.below(PIECES.len())]);
            cache.update(&font, &text, 14.0, 300.0, &mut cached);
            assert_eq!(
                rows(&cached),
                rows(&wrap_text_indexed(&font, &text, 14.0, 300.0)),
                "{name} step {step}"
            );
        }
        assert_eq!(
            cache.rows_resumed, 0,
            "{name}: not re-wrapped from the edit"
        );
    }
}

#[test]
fn rewrapping_a_long_line_from_its_edit_matches_a_full_wrap() {
    for (name, font) in fonts() {
        for seed in [3, 17] {
            for width in [90.0, 400.0, 800.0] {
                check_long_line_edits(name, &font, width, seed);
            }
        }
    }
}

/// A keystroke in the middle of a 200 KB line re-makes a few of its
/// thousands of rows (those within a shaping context or two of it), and
/// reports only the rows that changed.
#[test]
fn a_keystroke_in_a_long_line_remakes_a_few_rows() {
    for (name, font) in fonts() {
        let mut rng = Lcg(5);
        let mut text = long_line(&mut rng, 200_000, &ltr_pieces());
        let mut cache = WrapCache::default();
        let mut cached = Vec::new();
        cache.update(&font, &text, 14.0, 600.0, &mut cached);
        let total = cached.len();
        assert!(total > 1000, "{name}: setup, {total} rows");
        let at = floor_char_boundary(&text, text.len() / 2);
        text.insert(at, 'x');
        let before = cache.rows_resumed;
        let (update, _) = cache.update(&font, &text, 14.0, 600.0, &mut cached);
        let remade = cache.rows_resumed - before;
        assert!(remade > 0 && remade < 20, "{name}: {remade} rows re-made");
        let splice = cache.row_splice().expect("spliced");
        assert!(splice.old_hi - splice.lo < 20, "{name}: {splice:?}");
        match update {
            WrapUpdate::Spliced(Some((first, last, _))) => {
                assert!(first >= splice.lo && last < splice.new_hi, "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
        assert_eq!(
            rows(&cached),
            rows(&wrap_text_indexed(&font, &text, 14.0, 600.0)),
            "{name}"
        );
    }
}
