//! Tests for the on-screen keyboard's word suggestions and autocorrect
//! (`widgets::on_screen_keyboard::suggest`): completions ranked by how
//! common a word is, corrections of common typos weighted by key distance,
//! phone-style case, the conservative autocorrect rules a CAD app needs
//! (part names and formulas untouched), and learned words.

use std::time::Instant;

#[path = "keyboard_suggest/golden.rs"]
mod golden;
#[path = "keyboard_suggest/line_endings.rs"]
mod line_endings;
#[path = "keyboard_suggest/search_vs_brute_force.rs"]
mod search_vs_brute_force;
#[path = "keyboard_suggest/vocabulary.rs"]
mod vocabulary;

use agg_gui::widgets::on_screen_keyboard::suggest::probe;
use agg_gui::widgets::on_screen_keyboard::{
    word_before_caret, Suggestion, SuggestionEngine, SuggestionKind,
};

fn words(items: &[Suggestion]) -> Vec<&str> {
    items.iter().map(|s| s.word.as_str()).collect()
}

#[test]
fn completions_rank_common_words_first() {
    let engine = SuggestionEngine::english();
    let s = engine.suggest("th");
    assert_eq!(words(&s.items), ["the", "that", "this"]);
    assert!(s.items.iter().all(|i| i.kind == SuggestionKind::Completion));
    assert_eq!(s.autocorrect, None);
    // A real word is not replaced, and its completions follow it.
    let s = engine.suggest("the");
    assert_eq!(s.autocorrect, None);
    assert!(!words(&s.items).contains(&"the"));
    assert_eq!(s.items.len(), 3);
    assert!(s.items.iter().all(|i| i.word.starts_with("the")));
}

#[test]
fn common_typos_autocorrect() {
    let engine = SuggestionEngine::english();
    for (typed, want) in [
        ("teh", "the"),
        ("hte", "the"),
        ("recieve", "receive"),
        ("adress", "address"),
        ("wierd", "weird"),
        ("keybaord", "keyboard"),
        ("thier", "their"),
        ("untill", "until"),
        ("dont", "don't"),
        ("im", "I'm"),
    ] {
        let s = engine.suggest(typed);
        assert_eq!(s.autocorrect.as_deref(), Some(want), "{typed}: {s:?}");
        assert_eq!(s.items[0].word, want, "{typed}");
        assert_eq!(s.items[0].kind, SuggestionKind::Correction, "{typed}");
    }
}

#[test]
fn neighbouring_key_slip_beats_far_key_slip() {
    let engine = SuggestionEngine::english();
    // "s" touches "a" but is far from "u": "bag" before "bug".
    let s = engine.suggest("bsg");
    let list = words(&s.items);
    let bag = list.iter().position(|w| *w == "bag").expect("bag offered");
    assert!(
        list.iter()
            .position(|w| *w == "bug")
            .is_none_or(|bug| bag < bug),
        "{list:?}"
    );
    // "g" touches "h": "tge" is "the".
    assert_eq!(engine.autocorrect("tge").as_deref(), Some("the"));
}

#[test]
fn case_follows_the_typed_word() {
    let engine = SuggestionEngine::english();
    assert_eq!(engine.autocorrect("Teh").as_deref(), Some("The"));
    // All capitals is an acronym or part name in a CAD app: offered, not replaced.
    let s = engine.suggest("TEH");
    assert_eq!(s.autocorrect, None);
    assert_eq!(s.items.first().map(|i| i.word.as_str()), Some("THE"));
    assert_eq!(words(&engine.suggest("Th").items), ["The", "That", "This"]);
    assert_eq!(engine.autocorrect("i").as_deref(), Some("I"));
    assert_eq!(engine.autocorrect("i'm").as_deref(), Some("I'm"));
    assert_eq!(engine.autocorrect("I"), None);
}

#[test]
fn dictionary_words_are_never_replaced() {
    let engine = SuggestionEngine::english();
    for word in [
        "the", "ten", "cat", "weird", "address", "its", "it's", "don't", "The",
    ] {
        assert_eq!(engine.autocorrect(word), None, "{word}");
    }
}

#[test]
fn names_numbers_and_formulas_are_left_alone() {
    let engine = SuggestionEngine::english();
    for token in [
        "=Width/2",
        "Cube_2",
        "teh2",
        "3mm",
        "v1.2",
        "teh.",
        "x-axis",
        "MatterCAD",
        "tEh",
        "a",
        "q",
    ] {
        assert_eq!(engine.autocorrect(token), None, "{token}");
    }
    assert!(engine.suggest("=Width/2").items.is_empty());
    assert!(engine.suggest("Cube_2").items.is_empty());
}

#[test]
fn learned_words_are_suggested_and_never_corrected() {
    let mut engine = SuggestionEngine::english();
    assert!(engine.autocorrect("thier").is_some());
    assert!(engine.undo_autocorrect("thier"));
    assert_eq!(engine.autocorrect("thier"), None);
    assert!(engine.learn("MatterCAD"));
    let s = engine.suggest("Matte");
    assert_eq!(
        s.items.first().map(|i| i.word.as_str()),
        Some("MatterCAD"),
        "{s:?}"
    );
    assert_eq!(engine.autocorrect("MatterCAD"), None);
    assert!(engine.is_known("mattercad's"));
    assert!(engine.forget("thier"));
    assert!(engine.autocorrect("thier").is_some());
}

#[test]
fn learned_words_round_trip_as_text() {
    let mut engine = SuggestionEngine::english();
    assert!(engine.learn("MatterCAD"));
    assert!(engine.learn("thier"));
    assert!(engine.learn("Bézier"));
    assert!(!engine.learn("two words"));
    assert!(!engine.learn(""));
    assert!(!engine.learn("MatterCAD"));
    let text = engine.export_learned();
    assert_eq!(text, "Bézier\nMatterCAD\nthier\n");
    let mut other = SuggestionEngine::english();
    assert_eq!(other.import_learned(&text), 3);
    assert_eq!(other.export_learned(), text);
    assert_eq!(other.import_learned("\n  \nnew one\nfoo\n"), 1);
    assert_eq!(other.learned_len(), 4);
}

/// The search walks the embedded list as a trie and binary-searches it, so
/// the shipped file must stay sorted by lower case, then spelling, with a
/// band digit before every word.
#[test]
fn embedded_list_is_sorted_by_lower_case() {
    let data = include_str!("../assets/dictionaries/en.words");
    let mut prev: Option<(String, &str)> = None;
    let mut count = 0;
    for line in data.lines() {
        let (band, word) = line.split_at(1);
        assert!(matches!(band, "0" | "1" | "2" | "3" | "4"), "{line}");
        assert!(
            word.bytes().all(|b| b.is_ascii_alphabetic() || b == b'\''),
            "{line}"
        );
        let key = word.to_ascii_lowercase();
        if let Some((pk, pw)) = &prev {
            assert!(
                (pk.as_str(), *pw) < (key.as_str(), word),
                "{pw} then {word}"
            );
        }
        prev = Some((key, word));
        count += 1;
    }
    assert_eq!(count, 72_657);
}

#[test]
fn word_before_caret_is_the_last_token() {
    assert_eq!(word_before_caret("hello teh"), "teh");
    assert_eq!(word_before_caret("teh"), "teh");
    assert_eq!(word_before_caret("set =Width/2"), "=Width/2");
    assert_eq!(word_before_caret("ends with space "), "");
    assert_eq!(word_before_caret("tab\tthier"), "thier");
}

#[test]
fn answers_are_deterministic() {
    let engine = SuggestionEngine::english();
    for typed in ["th", "teh", "bsg", "a", "wierd", "keybaord"] {
        assert_eq!(engine.suggest(typed), engine.suggest(typed), "{typed}");
    }
}

/// Prints how long a suggestion takes, without asserting a time (machines
/// and debug builds differ); run with `--nocapture` (and `--release` for
/// the shipping number) to read it.
#[test]
fn suggestion_timing_report() {
    // A fresh parse, not the shared one other tests may already have made.
    let start = Instant::now();
    let parsed = probe::parse_english();
    let parse = start.elapsed();
    println!("parse of the embedded list ({parsed} words): {parse:?}");
    let engine = SuggestionEngine::english();
    let probes = [
        "t",
        "th",
        "teh",
        "recieve",
        "keybaord",
        "untill",
        "adress",
        "wierd",
        "hello",
        "zxqv",
        "internationalisation",
        "dont",
    ];
    let rounds = 20;
    let start = Instant::now();
    for _ in 0..rounds {
        for p in probes {
            std::hint::black_box(engine.suggest(p));
        }
    }
    let per_call = start.elapsed() / (rounds * probes.len() as u32);
    println!("suggest: mean {per_call:?}");
    for p in probes {
        let t = Instant::now();
        for _ in 0..rounds {
            std::hint::black_box(engine.suggest(p));
        }
        println!("  {p:>22}: {:?}", t.elapsed() / rounds);
    }
}
