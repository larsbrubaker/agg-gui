//! The dictionary walk must find exactly what scoring every word would:
//! a seeded sample of typed words is compared with a brute-force pass over
//! the whole list using the production cost function and the same filters
//! (first letter, length), so a pruning rule that skips reachable words fails.

use agg_gui::widgets::on_screen_keyboard::suggest::probe;
use agg_gui::widgets::on_screen_keyboard::SuggestionEngine;

const LIMIT: u16 = 20;

fn brute_force(typed: &str, words: &[&'static str]) -> Vec<(&'static str, u16)> {
    let first_ok = |w: &str| {
        w.chars()
            .next()
            .is_some_and(|c| probe::first_letter_allowed(typed, c))
    };
    let mut out: Vec<(&'static str, u16)> = words
        .iter()
        .filter(|w| w.len() <= typed.len() + probe::EXTRA_LETTERS && first_ok(w))
        .map(|w| (*w, probe::word_cost(w, typed)))
        .filter(|(_, cost)| *cost > 0 && *cost <= LIMIT)
        .collect();
    out.sort();
    out
}

fn searched(typed: &str) -> Vec<(&'static str, u16)> {
    let mut out = probe::search_corrections(typed, LIMIT);
    out.sort();
    out
}

/// A small linear congruential generator: the sample is the same every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }
}

/// `word` with one random slip: a substituted, swapped, dropped or added letter.
fn slip(rng: &mut Lcg, word: &str) -> String {
    let mut b: Vec<u8> = word.bytes().collect();
    let letter = b"abcdefghijklmnopqrstuvwxyz"[rng.next(26)];
    let at = rng.next(b.len());
    match rng.next(4) {
        0 => b[at] = letter,
        1 if b.len() >= 2 => {
            let at = at.min(b.len() - 2);
            b.swap(at, at + 1);
        }
        2 if b.len() >= 3 => {
            b.remove(at);
        }
        _ => b.insert(at, letter),
    }
    String::from_utf8(b).unwrap_or_default()
}

#[test]
fn search_finds_what_brute_force_finds() {
    let words: Vec<&'static str> = probe::dictionary_words().collect();
    let plain: Vec<&'static str> = words
        .iter()
        .copied()
        .filter(|w| (3..=10).contains(&w.len()) && w.bytes().all(|c| c.is_ascii_lowercase()))
        .collect();
    let mut rng = Lcg(0x5eed_2026_1204);
    let mut typed: Vec<String> = vec!["zgpae".into(), "actalbe".into()];
    for _ in 0..60 {
        let word = plain[rng.next(plain.len())];
        let mut t = slip(&mut rng, word);
        if rng.next(2) == 0 {
            t = slip(&mut rng, &t);
        }
        typed.push(t);
    }
    for t in &typed {
        assert_eq!(searched(t), brute_force(t, &words), "typed {t:?}");
    }
}

#[test]
fn swaps_past_a_pruned_row_are_still_found() {
    let engine = SuggestionEngine::english();
    let shape = engine.suggest("zgpae");
    assert!(
        probe::search_corrections("zgpae", LIMIT)
            .iter()
            .any(|(w, _)| *w == "shape"),
        "{shape:?}"
    );
    assert_ne!(engine.autocorrect("actalbe").as_deref(), Some("affable"));
}
