//! Tests for [`PenShaper`](super::pen_shaper): which fonts the unshaped fit
//! check (`surely_fits`) trusts, and what it costs to set up; which fonts the
//! one-glyph-per-byte path trusts, and that it gives the shaped numbers to
//! the bit. Its soundness on
//! random lines is in `widgets/text_area/incremental_wrap_tests.rs`.

use std::sync::Arc;
use std::time::Instant;

use ttf_parser::gsub::SubstitutionSubtable;

use super::pen_shaper::{ascii_bound_of, ascii_can_multiply, with_pen_shaper, PenRun, BOUND_SCANS};
use super::Font;

const CASCADIA: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");
const ARIAL: &[u8] = include_bytes!("../../../demo/assets/Arial-Regular.ttf");
const LIBERATION: &[u8] = include_bytes!("../../../demo/assets/LiberationSans-Regular.ttf");
const ALFA_SLAB: &[u8] = include_bytes!("../../../demo/assets/Alfa_Slab.ttf");

fn face(data: &[u8]) -> ttf_parser::Face<'_> {
    ttf_parser::Face::parse(data, 0).expect("font")
}

/// The printable ASCII bytes and tab, as mapped by every font here.
fn printable() -> [bool; 128] {
    let mut mapped = [false; 128];
    for (b, slot) in mapped.iter_mut().enumerate() {
        *slot = (32..127).contains(&b);
    }
    mapped
}

fn has_multiple_substitution(face: &ttf_parser::Face<'_>) -> bool {
    face.tables().gsub.is_some_and(|gsub| {
        gsub.lookups.into_iter().any(|lookup| {
            lookup
                .subtables
                .into_iter::<SubstitutionSubtable>()
                .any(|sub| matches!(sub, SubstitutionSubtable::Multiple(_)))
        })
    })
}

/// Cascadia Code has a multiple substitution, but for glyphs no ASCII text
/// reaches, and positions only marks: the code font the fit check is for.
#[test]
fn cascadia_is_trusted_though_it_has_a_multiple_substitution() {
    let cascadia = face(CASCADIA);
    assert!(has_multiple_substitution(&cascadia), "setup");
    assert!(!ascii_can_multiply(&cascadia, &printable()));
    let bound = ascii_bound_of(&cascadia).expect("Cascadia is trusted");
    assert!(bound.mapped[b'a' as usize] && bound.mapped[b'~' as usize]);
    assert!(bound.widest_em > 0.0);
}

/// A multiple substitution ASCII text can reach (Arial has one) is caught on
/// its own, apart from the font's kerning; so are a `kern` table (Liberation
/// Sans) and GPOS lookups beyond mark attachment (Alfa Slab, which has no
/// `kern` table and no multiple substitution).
#[test]
fn fonts_that_can_widen_ascii_text_are_not_trusted() {
    let arial = face(ARIAL);
    assert!(ascii_can_multiply(&arial, &printable()));
    assert!(ascii_bound_of(&arial).is_none());

    let liberation = face(LIBERATION);
    assert!(liberation.tables().kern.is_some(), "setup");
    assert!(ascii_bound_of(&liberation).is_none());

    let alfa = face(ALFA_SLAB);
    assert!(
        alfa.tables().kern.is_none() && !has_multiple_substitution(&alfa),
        "setup"
    );
    assert!(ascii_bound_of(&alfa).is_none());
}

/// The bound is worked out once per font, at the first fit check, not at
/// every shaper (every wrap, so every keystroke); a wrap that never checks a
/// fit (at unbounded width) never works it out.
#[test]
fn the_bound_is_scanned_once_per_font_and_only_when_asked() {
    let font = Font::from_slice(CASCADIA).expect("font");
    let scans = || BOUND_SCANS.with(|n| n.get());
    let before = scans();
    with_pen_shaper(&font, 13.0, |_| ());
    assert_eq!(scans(), before, "no fit check, no scan");
    for size in [13.0, 13.0, 20.0] {
        assert!(with_pen_shaper(&font, size, |s| s.surely_fits("let x = 1;", 400.0)));
    }
    assert_eq!(scans(), before + 1, "one scan for the font, at any size");
}

/// Setting a shaper up is per wrap, so per keystroke: with a large fallback
/// (a CJK face, ~30k glyphs) it must not scan every glyph's advance each time.
/// Prints the mean per call; ignored, as it times rather than asserts.
#[test]
#[ignore]
fn pen_shaper_setup_timing() {
    let Ok(cjk) = std::fs::read("C:/Windows/Fonts/msyh.ttc") else {
        eprintln!("no CJK system font to fall back on; skipped");
        return;
    };
    let fallback = Arc::new(Font::from_bytes(cjk).expect("cjk font"));
    let font = Font::from_slice(CASCADIA)
        .expect("font")
        .with_fallback(fallback);
    let reps = 200;
    let t = Instant::now();
    let mut fits = 0;
    for _ in 0..reps {
        fits += with_pen_shaper(&font, 13.0, |s| s.surely_fits("let x = 1;", 400.0)) as u32;
    }
    let per_call = t.elapsed().as_secs_f64() * 1000.0 / reps as f64;
    // What every call did before the bound was cached: read every advance of
    // the primary face and of its fallback.
    let cjk = std::fs::read("C:/Windows/Fonts/msyh.ttc").expect("read above");
    let t = Instant::now();
    let mut widest = 0u16;
    for _ in 0..reps {
        for data in [CASCADIA, &cjk[..]] {
            let f = face(data);
            for g in 0..f.number_of_glyphs() {
                widest = widest.max(f.glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0));
            }
        }
    }
    let scan = t.elapsed().as_secs_f64() * 1000.0 / reps as f64;
    eprintln!(
        "with_pen_shaper + one fit check: {per_call:.3} ms per call ({fits} fits); \
         the advance scan it used to run each call: {scan:.3} ms ({widest})"
    );
}

/// Cascadia Code shapes ASCII one glyph per byte at one advance (its
/// ligatures are same-width contextual alternates); the proportional fonts
/// do not qualify.
#[test]
fn cascadia_measures_ascii_without_shaping() {
    let bound = ascii_bound_of(&face(CASCADIA)).expect("trusted");
    assert!(bound.uniform_units.is_some());
    let alfa = Font::from_slice(ALFA_SLAB).expect("font");
    assert!(with_pen_shaper(&alfa, 13.0, |s| s
        .uniform_step("abc")
        .is_none()));
}

/// A deterministic generator (64-bit LCG), so failures replay.
fn lcg(state: &mut u64) -> usize {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*state >> 33) as usize
}

/// The unshaped advance and pen positions equal the shaped ones to the bit
/// for random ASCII text full of Cascadia's ligature sequences, at sizes and
/// letter spacings where the sums are not exact binary fractions.
#[test]
fn uniform_path_matches_shaping_to_the_bit() {
    use super::shape_cache::{clustered_glyphs, shaping_features};
    const PIECES: &[&str] = &[
        "->", "=>", "==", "===", "!=", "<=", ">=", "www", "<!--", "-->", "::", "/*", "*/",
        "{\"id\":", "[", "]", " ", "x", "0", "fi", "||", "&&", "#{", "..=", "|>",
    ];
    let font = Font::from_slice(CASCADIA).expect("font");
    let mut seed = 7u64;
    for size in [13.0, 14.3, 9.7] {
        for _ in 0..40 {
            let mut text = String::new();
            for _ in 0..(lcg(&mut seed) % 80) {
                text.push_str(PIECES[lcg(&mut seed) % PIECES.len()]);
            }
            let (fast_adv, fast_run) = with_pen_shaper(&font, size, |s| {
                assert!(s.uniform_step(&text).is_some() || text.is_empty());
                let mut run = PenRun::default();
                s.pen_positions(&text, &mut run);
                (s.advance(&text), run)
            });
            // The shaped numbers, as the slow path computes them.
            let shaped: Vec<(usize, f64)> = font.with_rb_face(|face| {
                let mut buffer = rustybuzz::UnicodeBuffer::new();
                buffer.push_str(&text);
                let out = rustybuzz::shape(face, shaping_features(&font), buffer);
                clustered_glyphs(&font, &text, size, &out, out.glyph_infos())
                    .into_iter()
                    .map(|(c, g)| (c, g.x_advance))
                    .collect()
            });
            assert_eq!(shaped.len(), text.len(), "one glyph per byte: {text:?}");
            let slow_adv: f64 = shaped.iter().map(|(_, a)| a + 0.0).sum();
            assert_eq!(fast_adv.to_bits(), slow_adv.to_bits(), "{text:?}");
            assert_eq!(
                fast_adv.to_bits(),
                super::measure_advance(&font, &text, size).to_bits()
            );
            let mut x = vec![0.0; text.len() + 1];
            for (c, a) in &shaped {
                x[c + 1] += a + 0.0;
            }
            for b in 1..x.len() {
                x[b] += x[b - 1];
            }
            let bits = |v: &[f64]| v.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&fast_run.x), bits(&x), "{text:?}");
            assert!(fast_run.cluster_start.iter().all(|&c| c));
        }
    }
}

/// rustybuzz enables its private feature tags on every shaping, and a
/// language system's required feature applies whatever its tag: a font's
/// lookups under either can change ASCII text, so they count as on when the
/// fast path is qualified.
#[test]
fn private_and_required_features_count_as_default() {
    use super::pen_shaper::is_default_feature;
    for tag in [b"Harf", b"HARF", b"Buzz", b"BUZZ", b"liga", b"kern"] {
        assert!(
            is_default_feature(ttf_parser::Tag::from_bytes(tag), 9, &[]),
            "{tag:?}"
        );
    }
    let ss01 = ttf_parser::Tag::from_bytes(b"ss01");
    assert!(!is_default_feature(ss01, 4, &[2]), "off by default");
    assert!(is_default_feature(ss01, 4, &[4]), "required");
}

/// The one-advance sum is proven over the features of the default shaper
/// for left-to-right text, so text measured under the hints of a
/// right-to-left script, or of a script whose shaper applies features of its
/// own (Indic, Arabic, Hangul, the universal shaper), is shaped, even in a
/// font whose ASCII it would otherwise sum; Latin, Greek, Cyrillic, Han and
/// no script at all are summed.
#[test]
fn only_default_shaper_ltr_hints_measure_without_shaping() {
    use super::{TextDirection, TextScript, TextShapeHints};
    let font = Font::from_slice(CASCADIA).expect("font");
    let ltr = Some(TextDirection::LeftToRight);
    let shaped = |hints: TextShapeHints| {
        let before = super::shaping_count();
        let mut run = PenRun::default();
        with_pen_shaper(&font, 13.0, |s| {
            s.advance_with("let x -> y", &hints);
            s.pen_positions_with("let x -> y", &hints, &mut run);
        });
        super::shaping_count() - before
    };
    for summed in [
        TextShapeHints::default(),
        TextShapeHints::new(None, ltr),
        TextShapeHints::new(Some(TextScript::LATIN), ltr),
        TextShapeHints::new(Some(TextScript::GREEK), ltr),
        TextShapeHints::new(Some(TextScript::CYRILLIC), ltr),
        TextShapeHints::new(Some(TextScript::HAN), ltr),
    ] {
        assert_eq!(shaped(summed), 0, "{summed:?} sums");
    }
    for complex in [
        TextShapeHints::new(None, Some(TextDirection::RightToLeft)),
        TextShapeHints::new(Some(TextScript::HEBREW), None),
        TextShapeHints::new(Some(TextScript::ARABIC), ltr),
        TextShapeHints::new(Some(TextScript::HANGUL), ltr),
        TextShapeHints::new(Some(TextScript::from_iso15924(*b"Deva")), ltr),
        TextShapeHints::new(Some(TextScript::from_iso15924(*b"Khmr")), ltr),
    ] {
        assert_eq!(shaped(complex), 2, "{complex:?} is shaped");
    }
}
