//! Internals opened to the crate's integration tests (`tests/keyboard_suggest.rs`),
//! hidden from the docs and not part of the API: the dictionary walk is
//! checked against a brute-force pass over every word with the same cost
//! function, the first-use parse is timed, and the list's parser is fed the
//! list with other line endings.

use super::dictionary::Dictionary;
use super::edit_cost::Query;
use super::search::{self, MAX_EXTRA_LETTERS};

/// Every word in the embedded list, in its order.
pub fn dictionary_words() -> impl Iterator<Item = &'static str> {
    let dict = Dictionary::english();
    (0..dict.len()).map(|i| dict.word(i))
}

/// Edit cost of typing `typed` for `word` (both lower-cased here).
pub fn word_cost(word: &str, typed: &str) -> u16 {
    Query::new(typed.to_ascii_lowercase().as_bytes())
        .word_cost(word.to_ascii_lowercase().as_bytes())
}

/// Whether the search considers words starting with `first` for `typed`.
pub fn first_letter_allowed(typed: &str, first: char) -> bool {
    let first = u8::try_from(first).unwrap_or(0).to_ascii_lowercase();
    Query::new(typed.to_ascii_lowercase().as_bytes()).first_letter_allowed(first)
}

/// Most letters a correction may have beyond the typed length.
pub const EXTRA_LETTERS: usize = MAX_EXTRA_LETTERS;

/// Every dictionary word the search finds within `limit` of `typed`, with
/// its cost, in the search's order.
pub fn search_corrections(typed: &str, limit: u16) -> Vec<(&'static str, u16)> {
    let dict = Dictionary::english();
    let query = Query::new(typed.to_ascii_lowercase().as_bytes());
    search::corrections(dict, &query, limit, 100_000, &|_| true)
        .into_iter()
        .map(|c| (dict.word(c.index), c.cost))
        .collect()
}

/// The ranked common words, which must all be in the embedded list.
pub fn common_words() -> &'static [&'static str] {
    super::common_words::COMMON_WORDS
}

/// Parses a fresh copy of the embedded list and returns its word count.
pub fn parse_english() -> usize {
    Dictionary::parse_english().len()
}

/// The words a parse of `data` (a word list in the embedded file's format)
/// finds, in order: what the list's parser reads from other line endings.
pub fn parse_words(data: &'static [u8]) -> Vec<&'static str> {
    let dict = Dictionary::parse(data);
    (0..dict.len()).map(|i| dict.word(i)).collect()
}

/// Whether `word` is on the curated sensitive list (`sensitive_words.rs`).
pub fn is_sensitive(word: &str) -> bool {
    super::sensitive_words::sensitive_words().contains(&word.to_ascii_lowercase())
}
