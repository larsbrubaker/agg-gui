//! A set of words beside the embedded list: the user's learned words, and
//! the vocabulary the app (or the engine itself, for chat words) supplies.
//!
//! [`super::SuggestionEngine`] holds two: learned words are the user's and
//! are what `export_learned` writes; vocabulary is supplied fresh each run
//! and never exported. Both are known words (never autocorrected) and both
//! are offered as completions and corrections. Words are keyed by ASCII lower
//! case in a `BTreeMap`, so iteration, and with it every answer, is in a
//! fixed order.

use std::collections::BTreeMap;

use super::edit_cost::Query;
use super::search::MAX_EXTRA_LETTERS;
use super::{Found, SuggestionKind, MAX_WORD_BYTES};

#[derive(Clone, Debug, Default)]
pub(super) struct WordSet {
    /// Words by lower case, spelled as given.
    words: BTreeMap<String, String>,
}

impl WordSet {
    /// Adds `word` as spelled. Returns `false` for an empty word, one with
    /// whitespace or control characters, one longer than 48 bytes, or one
    /// already here with this spelling.
    pub fn insert(&mut self, word: &str) -> bool {
        let word = word.trim();
        if word.is_empty()
            || word.len() > MAX_WORD_BYTES
            || word.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return false;
        }
        let key = word.to_ascii_lowercase();
        if self.words.get(&key).is_some_and(|w| w == word) {
            return false;
        }
        self.words.insert(key, word.to_string());
        true
    }

    pub fn remove(&mut self, word: &str) -> bool {
        self.words
            .remove(&word.trim().to_ascii_lowercase())
            .is_some()
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.words.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    /// The words in key order, as spelled.
    pub fn spellings(&self) -> impl Iterator<Item = &String> {
        self.words.values()
    }

    /// Words longer than `key` (lower case) that start with it.
    pub fn completions(&self, key: &str, score: u16) -> Vec<Found> {
        self.words
            .range(key.to_string()..)
            .take_while(|(k, _)| k.starts_with(key))
            .filter(|(k, _)| k.len() > key.len())
            .map(|(_, word)| Found {
                score,
                cost: 0,
                word: "",
                owned: Some(word.clone()),
                kind: SuggestionKind::Completion,
            })
            .collect()
    }

    /// Words within `limit` edit cost of the query, scored with `penalty`.
    pub fn corrections(&self, query: &Query, limit: u16, penalty: u16) -> Vec<Found> {
        let typed_len = query.typed.len();
        self.words
            .iter()
            .filter(|(k, _)| {
                k.len() <= typed_len + MAX_EXTRA_LETTERS && typed_len <= k.len() + MAX_EXTRA_LETTERS
            })
            .filter_map(|(k, word)| {
                let cost = query.word_cost(k.as_bytes());
                (cost > 0 && cost <= limit).then(|| Found {
                    score: cost + penalty,
                    cost,
                    word: "",
                    owned: Some(word.clone()),
                    kind: SuggestionKind::Correction,
                })
            })
            .collect()
    }
}
