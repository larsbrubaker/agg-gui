//! [`SuggestionEngine`]: the rules of `mod.rs`'s header put together over
//! the embedded list (`dictionary.rs`, searched by `search.rs`), the user's
//! learned words and the supplied vocabulary (`word_set.rs`).

use super::case::{apply_case, case_pattern, is_plain_word, CasePattern};
use super::common_words::CHAT_WORDS;
use super::dictionary::{Dictionary, LEARNED_PENALTY, VOCABULARY_PENALTY};
use super::edit_cost::{Query, MISSED_APOSTROPHE};
use super::word_set::WordSet;
use super::{
    autocorrect_limit, search, suggestion_limit, Found, Suggestion, SuggestionKind, Suggestions,
    AUTOCORRECT_MARGIN, COMPLETION_COST, LOWER_CASE_NAME_MAX_COST, MAX_SUGGESTIONS, MAX_WORD_BYTES,
};

/// Suggestions and autocorrect over the English list, the user's learned
/// words and the vocabulary the app supplies.
#[derive(Clone, Debug)]
pub struct SuggestionEngine {
    /// The user's words: exported, imported, learned by undoing an autocorrect.
    learned: WordSet,
    /// Words the app supplies each run, and the chat words: known and
    /// suggested, never exported.
    vocabulary: WordSet,
}

impl Default for SuggestionEngine {
    fn default() -> Self {
        SuggestionEngine::english()
    }
}

impl SuggestionEngine {
    /// An engine with no learned words; its vocabulary holds the chat words
    /// people type that no dictionary lists ("ok", "lol", "btw"). Parses the
    /// embedded list on the first call in the process; later calls are free.
    pub fn english() -> Self {
        let _ = Dictionary::english();
        let mut vocabulary = WordSet::default();
        for word in CHAT_WORDS {
            vocabulary.insert(word);
        }
        SuggestionEngine {
            learned: WordSet::default(),
            vocabulary,
        }
    }

    /// Whether `word` is in the list, learned or in the vocabulary. A
    /// lower-case list word matches in any case; one the list spells with
    /// capitals matches only as spelled or typed all in capitals ("UT",
    /// "Nov", "Kevin": "ut", "nov" and "kevin" are not known, and compete
    /// as corrections), except "I" and its contractions and the offensive
    /// words, which are left alone in any case. A word ending in `'s` counts
    /// when its stem does ("Lars's" once "Lars" is learned), and one ending
    /// in `s'` when the word without the apostrophe does ("dogs'").
    pub fn is_known(&self, word: &str) -> bool {
        let known = |w: &str| {
            let key = w.to_ascii_lowercase();
            !w.is_empty()
                && (in_dictionary(w)
                    || self.learned.contains_key(&key)
                    || self.vocabulary.contains_key(&key))
        };
        let lower = word.to_ascii_lowercase();
        let stem = |suffix_len: usize| &word[..word.len() - suffix_len];
        known(word)
            || (lower.ends_with("'s") && known(stem(2)))
            || (lower.ends_with("s'") && known(stem(1)))
    }

    /// Adds `word` to the learned words, as spelled. Returns `false` for an
    /// empty word, one with whitespace or control characters, one longer
    /// than 48 bytes, or one already learned with this spelling.
    pub fn learn(&mut self, word: &str) -> bool {
        self.learned.insert(word)
    }

    /// Removes a learned word (any case). Returns whether it was learned.
    pub fn forget(&mut self, word: &str) -> bool {
        self.learned.remove(word)
    }

    /// The user undid an autocorrect that replaced `original`: learn it, so
    /// it is never corrected again.
    pub fn undo_autocorrect(&mut self, original: &str) -> bool {
        self.learn(original)
    }

    /// Learned words, one per line, sorted by lower case: the text the app
    /// stores and later hands back to [`Self::import_learned`]. Vocabulary
    /// is not included.
    pub fn export_learned(&self) -> String {
        let mut out = String::new();
        for word in self.learned.spellings() {
            out.push_str(word);
            out.push('\n');
        }
        out
    }

    /// Learns every word in `text` (one per line, as [`Self::export_learned`]
    /// writes; blank and invalid lines are skipped). Returns how many were new.
    pub fn import_learned(&mut self, text: &str) -> usize {
        text.lines().filter(|line| self.learn(line)).count()
    }

    /// Number of learned words.
    pub fn learned_len(&self) -> usize {
        self.learned.len()
    }

    /// Adds words the app knows its users type ("chamfer", "infill",
    /// "workplane"): known, so never autocorrected, and suggested, but not
    /// the user's own, so [`Self::export_learned`] leaves them out. The app
    /// supplies them again each run. Invalid words are skipped (as
    /// [`Self::learn`]). Returns how many were new.
    pub fn add_vocabulary<'a>(&mut self, words: impl IntoIterator<Item = &'a str>) -> usize {
        words
            .into_iter()
            .filter(|word| self.vocabulary.insert(word))
            .count()
    }

    /// Only the autocorrect decision for `typed` (see [`Suggestions::autocorrect`]).
    pub fn autocorrect(&self, typed: &str) -> Option<String> {
        self.suggest(typed).autocorrect
    }

    /// Suggestions for `typed`, the word before the caret (see
    /// [`word_before_caret`](super::word_before_caret)). Anything that isn't a plain word gets none,
    /// except completions of learned and vocabulary words.
    pub fn suggest(&self, typed: &str) -> Suggestions {
        if typed.is_empty() || typed.len() > MAX_WORD_BYTES {
            return Suggestions::default();
        }
        let key = typed.to_ascii_lowercase();
        let pattern = case_pattern(typed);
        let mut found = self.set_completions(&key);
        if !is_plain_word(typed) {
            return finish(typed, pattern, found, None);
        }
        let dict = Dictionary::english();
        let accept = offerable(dict, key.contains('\''));
        for c in search::completions(dict, key.as_bytes(), 8, &accept) {
            found.push(Found {
                score: c.score + COMPLETION_COST,
                cost: 0,
                word: dict.word(c.index),
                owned: None,
                kind: SuggestionKind::Completion,
            });
        }
        let mut autocorrect = None;
        if self.is_known(typed) {
            autocorrect = self.recased(&key, pattern);
            // A known word may still be a contraction typed without its
            // apostrophe ("cant", "well", "its"): offer it, never force it.
            let query = Query::new(key.as_bytes());
            found.extend(
                dictionary_corrections(dict, &query, 2 * MISSED_APOSTROPHE)
                    .filter(|f| f.word.contains('\'')),
            );
        } else if pattern != CasePattern::Mixed && key.len() >= 2 {
            let mut fixes = self.corrections(dict, &key);
            // The list's capitalised spelling of the same letters ("Kevin"
            // for "kevin", "Abel" for "abel", "UT" for "ut") competes like any
            // correction, at its frequency penalty alone: "kevin" becomes
            // "Kevin", "abel" becomes "able".
            let accept = offerable(dict, key.contains('\''));
            fixes.extend(
                dict.exact(key.as_bytes())
                    .filter(|&i| accept(i))
                    .map(|i| Found {
                        score: u16::from(dict.penalty(i)),
                        cost: 0,
                        word: dict.word(i),
                        owned: None,
                        kind: SuggestionKind::Correction,
                    }),
            );
            fixes.sort_by(|a, b| a.rank().cmp(&b.rank()));
            // An all-capitals token ("CPU", "PETG") is likely an acronym or
            // a part name: offer fixes, never replace it.
            let may_replace = matches!(pattern, CasePattern::Lower | CasePattern::Title);
            // A lower-case typo goes to a lower-case word whenever one is
            // within the limit ("glod" to "good", "pacheck" to "paycheck");
            // to a name only when none is and the name is one cheap slip away
            // ("kevni" to "Kevin").
            let lower = pattern == CasePattern::Lower;
            let limit = autocorrect_limit(key.len());
            let lower_ok = |f: &Found| !has_capitals(f.spelling()) || is_i_word(f.spelling());
            let words_only = lower && fixes.iter().any(|f| lower_ok(f) && f.cost <= limit);
            let pool: Vec<&Found> = fixes
                .iter()
                .filter(|f| {
                    !lower
                        || lower_ok(f)
                        || f.cost == 0
                        || (!words_only && f.cost <= LOWER_CASE_NAME_MAX_COST)
                })
                .collect();
            if let Some(best) = pool.first().filter(|_| may_replace) {
                // The runner-up is the next different word: "Word" or
                // "word's" is the same choice as "word".
                let clear = pool
                    .iter()
                    .skip(1)
                    .find(|f| !same_letters(f.spelling(), best.spelling()))
                    .is_none_or(|next| next.score >= best.score + AUTOCORRECT_MARGIN);
                if best.cost <= limit && clear {
                    // Typed in lower case, keep lower case where the list has
                    // it: "pharaohs" over "Pharaohs".
                    let spelled = pool
                        .iter()
                        .find(|f| {
                            pattern == CasePattern::Lower
                                && !has_capitals(f.spelling())
                                && same_letters(f.spelling(), best.spelling())
                        })
                        .unwrap_or(best);
                    autocorrect = Some(apply_case(pattern, spelled.spelling()));
                }
            }
            found.extend(fixes);
        }
        finish(typed, pattern, found, autocorrect)
    }

    /// For "I" and its contractions typed in lower case ("i", "i'm"), and
    /// not learned or supplied that way: the capitalised spelling. Other
    /// capitalised words ("monday", "kevin") are not known in lower case,
    /// so they compete as corrections instead.
    fn recased(&self, key: &str, pattern: CasePattern) -> Option<String> {
        if pattern != CasePattern::Lower
            || self.learned.contains_key(key)
            || self.vocabulary.contains_key(key)
        {
            return None;
        }
        let dict = Dictionary::english();
        let range = dict.exact(key.as_bytes());
        // "I" wins even though the list also has the letter "i".
        let i_word = range.clone().map(|i| dict.word(i)).find(|w| is_i_word(w));
        i_word.map(str::to_string)
    }

    fn set_completions(&self, key: &str) -> Vec<Found> {
        let mut out = self
            .learned
            .completions(key, u16::from(LEARNED_PENALTY) + COMPLETION_COST);
        out.extend(
            self.vocabulary
                .completions(key, u16::from(VOCABULARY_PENALTY) + COMPLETION_COST),
        );
        out
    }

    fn corrections(&self, dict: &Dictionary, key: &str) -> Vec<Found> {
        let limit = suggestion_limit(key.len());
        let query = Query::new(key.as_bytes());
        let mut out: Vec<Found> = dictionary_corrections(dict, &query, limit).collect();
        out.extend(
            self.learned
                .corrections(&query, limit, u16::from(LEARNED_PENALTY)),
        );
        out.extend(
            self.vocabulary
                .corrections(&query, limit, u16::from(VOCABULARY_PENALTY)),
        );
        out
    }
}

/// Which dictionary words may be offered: never a sensitive word
/// (`sensitive_words.rs`), and a noun's possessive only when the user typed
/// an apostrophe.
fn offerable(dict: &Dictionary, typed_apostrophe: bool) -> impl Fn(usize) -> bool + '_ {
    move |i| !dict.is_sensitive(i) && (typed_apostrophe || !dict.is_noun_possessive(i))
}

/// Whether the list holds `word` under [`SuggestionEngine::is_known`]'s case rule.
fn in_dictionary(word: &str) -> bool {
    let dict = Dictionary::english();
    let typed_capitals = case_pattern(word) == CasePattern::Upper;
    dict.exact(word.to_ascii_lowercase().as_bytes()).any(|i| {
        let entry = dict.word(i);
        // A sensitive word typed in any case is left alone, never recased.
        !has_capitals(entry)
            || entry == word
            || typed_capitals
            || is_i_word(entry)
            || dict.is_sensitive(i)
    })
}

/// "I" and its contractions, the capitalised words a lower-case typo may become.
fn is_i_word(word: &str) -> bool {
    word == "I" || word.starts_with("I'")
}

fn has_capitals(word: &str) -> bool {
    word.bytes().any(|b| b.is_ascii_uppercase())
}

/// Whether two spellings differ only in case and apostrophes.
fn same_letters(a: &str, b: &str) -> bool {
    let letters = |s: &str| {
        s.bytes()
            .filter(|&c| c != b'\'')
            .map(|c| c.to_ascii_lowercase())
            .collect::<Vec<u8>>()
    };
    letters(a) == letters(b)
}

fn dictionary_corrections<'d>(
    dict: &'d Dictionary,
    query: &Query,
    limit: u16,
) -> impl Iterator<Item = Found> + 'd {
    let accept = offerable(dict, query.typed.contains(&b'\''));
    // Room for the names that crowd the top few, so the best lower-case
    // words are still among the candidates.
    search::corrections(dict, query, limit, 16, &accept)
        .into_iter()
        .map(|c| Found {
            score: c.score,
            cost: c.cost,
            word: dict.word(c.index),
            owned: None,
            kind: SuggestionKind::Correction,
        })
}

/// Orders `found` (autocorrect first), applies case, drops the typed word
/// and repeats, and keeps [`MAX_SUGGESTIONS`].
fn finish(
    typed: &str,
    pattern: CasePattern,
    mut found: Vec<Found>,
    autocorrect: Option<String>,
) -> Suggestions {
    found.sort_by(|a, b| a.rank().cmp(&b.rank()));
    let mut items: Vec<Suggestion> = Vec::with_capacity(MAX_SUGGESTIONS);
    if let Some(word) = &autocorrect {
        items.push(Suggestion {
            word: word.clone(),
            kind: SuggestionKind::Correction,
        });
    }
    for f in &found {
        if items.len() == MAX_SUGGESTIONS {
            break;
        }
        let word = apply_case(pattern, f.spelling());
        if word == typed || items.iter().any(|s| s.word == word) {
            continue;
        }
        items.push(Suggestion { word, kind: f.kind });
    }
    Suggestions { items, autocorrect }
}
