//! Tests for the cache of broken lines (`break_cache.rs`): it gives what
//! breaking the text gives, whatever changed since, shapes nothing for what it
//! holds, and holds no more than its budget.

use std::rc::Rc;

use super::break_cache::{break_uncached, broken_lines, clear_break_cache, BreakCache, Key};
use super::{measure_advance_with, shaping_count};
use super::{BreakLook, BreakOff, BrokenLine, Font, TextShapeHints};

const ARIAL: &[u8] = include_bytes!("../../../demo/assets/Arial-Regular.ttf");
const CODE: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");

fn font(data: &[u8]) -> Font {
    Font::from_slice(data).expect("test font")
}

/// A number below `n` from a fixed sequence.
fn next(state: &mut u64, n: usize) -> usize {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*state >> 33) as usize % n
}

/// A text of a few stretches of paths, words, spaces, marks and scripts.
pub(crate) fn random_text(state: &mut u64) -> String {
    let parts = [
        "/srv/AVA.To/",
        "file-10.tar.gz",
        " ",
        "  ",
        "ffi",
        "e\u{301}",
        "\u{5d0}\u{5d1}",
        "\u{645}\u{631}",
        "\u{1f469}\u{200d}\u{1f4bb}",
        "W",
        "a word",
        "0123456789",
        "\u{4e2d}",
        "a\u{300}\u{301}\u{302}\u{303}",
        "->=",
        "Ty.",
    ];
    let count = next(state, 9);
    (0..count)
        .map(|_| parts[next(state, parts.len())])
        .collect()
}

#[test]
fn it_gives_what_breaking_gives() {
    clear_break_cache();
    let fonts = [
        font(ARIAL),
        font(ARIAL).with_tabular_digits(true),
        font(CODE),
    ];
    let mut state = 7;
    // Few texts, so that most are asked for again under another look.
    let texts: Vec<String> = (0..40).map(|_| random_text(&mut state)).collect();
    for _ in 0..3000 {
        let text = &texts[next(&mut state, texts.len())];
        let look = BreakLook {
            font: &fonts[next(&mut state, fonts.len())],
            size: [12.0, 14.0][next(&mut state, 2)],
            left_to_right: next(&mut state, 2) == 0,
        };
        let width = [0.0, 9.0, 40.0, 40.5, 90.0][next(&mut state, 5)];
        let part = [BreakOff::EveryLine, BreakOff::FirstLine][next(&mut state, 2)];
        crate::font_settings::set_interval([0.0, 0.1][next(&mut state, 2)]);
        let lines = broken_lines(look, text, width, part);
        assert_eq!(*lines, *break_uncached(look, text, width, part), "{text:?}");
        for line in lines.iter() {
            let line_text = &text[line.range.clone()];
            let hints = if look.left_to_right {
                TextShapeHints::left_to_right(line_text)
            } else {
                TextShapeHints::default()
            };
            let advance = measure_advance_with(look.font, line_text, look.size, &hints);
            assert_eq!(line.width, advance, "{line_text:?} of {text:?}");
        }
        if part == BreakOff::FirstLine {
            assert_eq!(lines.len(), 1, "{text:?}");
        }
    }
    crate::font_settings::set_interval(0.0);
}

#[test]
fn a_text_it_holds_is_not_shaped_again() {
    clear_break_cache();
    let font = font(ARIAL);
    let shaped = |font: &Font, size: f64, width: f64, text: &str| {
        let before = shaping_count();
        let look = BreakLook {
            font,
            size,
            left_to_right: false,
        };
        broken_lines(look, text, width, BreakOff::EveryLine);
        shaping_count() - before
    };
    let path = "/srv/data/2026/some-quite-long-directory/file.txt";
    assert!(shaped(&font, 14.0, 80.0, path) > 0);
    assert_eq!(shaped(&font, 14.0, 80.0, path), 0);
    assert!(shaped(&font, 14.0, 81.0, path) > 0);
    assert!(shaped(&font, 15.0, 80.0, path) > 0);
    assert!(shaped(&font, 14.0, 80.0, &path[1..]) > 0);
    let tabular = font.variant_with_tabular_digits();
    assert!(shaped(&tabular, 14.0, 80.0, path) > 0);
    // What it was asked for before is still held.
    assert_eq!(shaped(&font, 14.0, 80.0, path), 0);
}

fn lines(n: usize) -> Rc<[BrokenLine]> {
    let line = |i| BrokenLine {
        range: i..i + 1,
        width: 1.0,
    };
    (0..n).map(line).collect()
}

#[test]
fn it_holds_no_more_than_its_budget() {
    const TEST_BUDGET: usize = 40_000;
    let mut cache = BreakCache::new(TEST_BUDGET);
    let key = Key::of_width(1);
    let mut state = 3;
    let mut most = 0;
    cache.insert(key, "in use", lines(2));
    for i in 0..5000 {
        cache.insert(key, &i.to_string(), lines(next(&mut state, 9)));
        assert!(cache.cost <= TEST_BUDGET);
        assert_eq!(cache.cost, cache.counted_cost());
        most = most.max(cache.len());
        // Read at every turn, so never dropped, as the newest is not.
        assert!(cache.get(&key, "in use").is_some());
        assert!(cache.get(&key, &i.to_string()).is_some());
    }
    assert!(most > 50, "{most}");
    let held = cache.len();
    cache.insert(key, &"x".repeat(TEST_BUDGET), lines(1));
    assert_eq!(cache.len(), held, "too large to be worth the others");
    assert!(cache.get(&Key::of_width(2), "in use").is_none());
}

#[test]
fn tiny_texts_take_no_more_memory_than_its_budget() {
    const TEST_BUDGET: usize = 1 << 20;
    let mut cache = BreakCache::new(TEST_BUDGET);
    let (mut dropped, mut held) = (0, 0);
    for i in 0..20_000 {
        cache.insert(Key::of_width(1), &i.to_string(), lines(1));
        dropped += usize::from(cache.len() < held);
        held = cache.len();
        let memory = cache.memory();
        assert!(memory <= TEST_BUDGET, "{memory} for {held} texts");
        // Its table starts with a few places, more than its first texts need.
        if held > 8 {
            assert!(memory <= cache.cost, "{memory} counted as {}", cache.cost);
        }
    }
    assert!(dropped > 2, "{dropped}");
}

#[test]
fn two_texts_with_one_hash_are_not_taken_for_each_other() {
    let mut cache = BreakCache::new(1 << 16);
    let key = Key::of_width(1);
    cache.insert(key, "one", lines(1));
    cache.collide(&key, "one", "two");
    assert!(cache.get(&key, "two").is_none());
    cache.insert(key, "two", lines(2));
    assert_eq!(cache.get(&key, "two").expect("held").len(), 2);
    assert_eq!((cache.len(), cache.cost), (1, cache.counted_cost()));
}
