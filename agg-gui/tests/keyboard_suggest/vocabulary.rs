//! What counts as a known word beyond the plain list: contractions typed
//! without their apostrophe, plural possessives, people's names, acronyms,
//! chat words and the vocabulary an app supplies.

use agg_gui::widgets::on_screen_keyboard::SuggestionEngine;

fn offers(engine: &SuggestionEngine, typed: &str, want: &str) -> bool {
    engine.suggest(typed).items.iter().any(|i| i.word == want)
}

#[test]
fn contractions_without_apostrophes_are_restored() {
    let engine = SuggestionEngine::english();
    for (typed, want) in [
        ("ive", "I've"),
        ("youd", "you'd"),
        ("itll", "it'll"),
        ("didnt", "didn't"),
        ("yall", "y'all"),
        ("theyre", "they're"),
        ("wouldnt", "wouldn't"),
    ] {
        assert_eq!(engine.autocorrect(typed).as_deref(), Some(want), "{typed}");
    }
}

#[test]
fn known_words_offer_their_contraction_without_replacing() {
    let engine = SuggestionEngine::english();
    for (typed, want) in [
        ("cant", "can't"),
        ("wont", "won't"),
        ("ill", "I'll"),
        ("its", "it's"),
        ("lets", "let's"),
        ("well", "we'll"),
    ] {
        assert_eq!(engine.autocorrect(typed), None, "{typed}");
        assert!(
            offers(&engine, typed, want),
            "{typed}: {:?}",
            engine.suggest(typed)
        );
    }
}

#[test]
fn plural_possessives_are_known() {
    let engine = SuggestionEngine::english();
    for word in ["dogs'", "parents'", "Parents'"] {
        assert!(engine.is_known(word), "{word}");
        assert_eq!(engine.autocorrect(word), None, "{word}");
    }
    assert!(!engine.is_known("xqzs'"));
}

#[test]
fn names_are_not_corrected() {
    let engine = SuggestionEngine::english();
    for name in [
        "Kevin", "Brandon", "Megan", "Sean", "Jeff", "Nate", "Lauren",
    ] {
        assert!(engine.is_known(name), "{name}");
        assert_eq!(engine.autocorrect(name), None, "{name}");
    }
    // Typed in lower case a name is not known; it competes as a correction,
    // and where no lower-case word is close it gets its capital back.
    assert!(!engine.is_known("kevin"));
    assert_eq!(engine.autocorrect("kevin").as_deref(), Some("Kevin"));
    assert_eq!(engine.autocorrect("abel").as_deref(), Some("able"));
}

#[test]
fn acronyms_are_never_replaced() {
    let engine = SuggestionEngine::english();
    for token in ["CPU", "RGB", "PETG", "JSON", "GCODE", "STL", "TEH"] {
        assert_eq!(engine.autocorrect(token), None, "{token}");
    }
    assert!(offers(&engine, "TEH", "THE"));
}

#[test]
fn chat_words_are_known() {
    let engine = SuggestionEngine::english();
    for word in ["ok", "okay", "hmm", "thx", "lol", "btw", "Lol", "idk"] {
        assert!(engine.is_known(word), "{word}");
        assert_eq!(engine.autocorrect(word), None, "{word}");
    }
    assert_eq!(engine.export_learned(), "");
}

#[test]
fn app_vocabulary_is_known_suggested_and_not_exported() {
    let mut engine = SuggestionEngine::english();
    assert!(!engine.is_known("workplane"));
    assert_eq!(
        engine.add_vocabulary(["chamfer", "infill", "gcode", "workplane", "two words"]),
        4
    );
    assert_eq!(engine.add_vocabulary(["infill"]), 0);
    assert!(engine.is_known("workplane"));
    assert_eq!(engine.autocorrect("gcode"), None);
    assert_eq!(engine.autocorrect("infill"), None);
    assert!(offers(&engine, "workpl", "workplane"));
    assert_eq!(
        engine.autocorrect("workplnae").as_deref(),
        Some("workplane")
    );
    assert_eq!(engine.export_learned(), "");
    assert_eq!(engine.learned_len(), 0);
}

#[test]
fn every_ranked_common_word_is_in_the_list() {
    use agg_gui::widgets::on_screen_keyboard::suggest::probe;
    let words: std::collections::HashSet<&str> = probe::dictionary_words().collect();
    for word in probe::common_words() {
        assert!(words.contains(word), "{word} is ranked but not in the list");
    }
}

#[test]
fn offensive_words_are_never_offered_unasked() {
    use agg_gui::widgets::on_screen_keyboard::suggest::probe;
    let mut engine = SuggestionEngine::english();
    let typos = [
        "cocl",
        "admn",
        "alut",
        "rapw",
        "reatrd",
        "wahittier",
        "biych",
        "nigge",
        "nigg",
        "fagg",
        "faggo",
        "retar",
        "cu",
        "cun",
        "cuz",
        "fuc",
        "shi",
        "bitc",
        "dam",
        "pis",
    ];
    for typed in typos {
        let s = engine.suggest(typed);
        assert!(
            s.autocorrect
                .as_deref()
                .is_none_or(|w| !probe::is_sensitive(w)),
            "{typed}: {s:?}"
        );
        assert!(
            s.items.iter().all(|i| !probe::is_sensitive(&i.word)),
            "{typed}: {s:?}"
        );
    }
    // Typed on purpose, such a word is known and left alone.
    assert!(probe::is_sensitive("damn"));
    assert!(engine.is_known("damn"));
    assert_eq!(engine.autocorrect("damn"), None);
    // The user's own word is offered as usual.
    assert!(engine.learn("damn"));
    assert!(offers(&engine, "dam", "damn"));
}
