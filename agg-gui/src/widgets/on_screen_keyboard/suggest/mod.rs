//! # Word suggestions and autocorrect for the on-screen keyboard
//!
//! The engine behind the keyboard's suggestion strip: given the word being
//! typed, [`SuggestionEngine::suggest`] answers with up to three words, best
//! first, each a [`SuggestionKind::Completion`] (the typed letters start it)
//! or a [`SuggestionKind::Correction`] (a likely misspelling of it), and an
//! `autocorrect` word to put in place of the typed one when the user ends it
//! with a space or punctuation. It holds no UI and no storage: the keyboard
//! owns the strip and the space key; the app persists the learned words
//! with [`SuggestionEngine::export_learned`] and
//! [`SuggestionEngine::import_learned`], and supplies its own terms each run
//! with [`SuggestionEngine::add_vocabulary`].
//!
//! ## How it decides
//!
//! - **Words**: the embedded English list (`dictionary.rs`: SCOWL, about
//!   73,000 words, names and abbreviations in five frequency bands, the most common words
//!   ranked within the top band by `common_words.rs`), the user's learned
//!   words, and the vocabulary (`word_set.rs`): chat words ("ok", "lol")
//!   and the app's terms, known and suggested but never exported.
//! - **Completions** rank by how common the word is, shorter first on a tie.
//! - **Corrections** cost what the slip is likely to cost on a phone
//!   (`edit_cost.rs`): a neighbouring key half a far one, swapped letters,
//!   a doubled or missed doubled letter and a missed apostrophe cheaper
//!   still; up to two mistakes, plus the word's frequency penalty. Only
//!   words starting with the typed first letter, a key touching it or the
//!   typed second letter are considered, as people rarely miss the first key.
//! - **Case** carries over as on a phone: "Teh" gives "The", "TEH" offers
//!   "THE"; a word the list spells with capitals keeps them ("i" gives "I",
//!   "im" gives "I'm").
//! - **Apostrophes**: a contraction typed without one is restored ("youd"
//!   to "you'd"); when the typed word is itself a word ("cant", "well",
//!   "its"), the contraction is only offered in the strip.
//! - **Autocorrect is conservative**: it never replaces a known word (the
//!   list, learned or vocabulary words; a word the list spells with capitals
//!   only as spelled, so "UT", "Nov" and "I'm" are known but "ut", "nov"
//!   and "kevin" compete as corrections, the capitalised spelling at its
//!   frequency alone: "kevin" becomes "Kevin", "abel" becomes "able"),
//!   apart from restoring the capitals of "I" ("i" to "I"); never a token
//!   with anything but letters and apostrophes (`Cube_2`, `=Width/2`, `3mm`,
//!   `v1.2`), never one with capitals inside it ("MatterCAD") or all in
//!   capitals ("CPU", "PETG": acronyms and part names, offered fixes only),
//!   never a single letter other than "i"; and only when the best correction
//!   is cheap for the word's length and beats the next one by a clear margin
//!   (a spelling differing only in case or apostrophes is not "the next
//!   one"). A capitalised word (a name) replaces a lower-case typo only when
//!   no lower-case word is within the limit and it is one cheap slip away
//!   ("kevni" to "Kevin", but "pacheck" to "paycheck"); a lower-case
//!   spelling of the same letters is kept ("pharaohs", not "Pharaohs"), and
//!   a noun's possessive ("word's") is offered only when an apostrophe was
//!   typed.
//! - **Offensive words** (`sensitive_words.rs`: profanity, sexual terms,
//!   slurs) are never offered or autocorrected to, so a slip never becomes
//!   an insult; typed on purpose they are known and left alone, and a
//!   learned or vocabulary word with the same spelling is offered as usual.
//! - **Learned and vocabulary words** are suggested and never corrected away. Undoing an
//!   autocorrect (Backspace right after it) learns the word the user typed
//!   ([`SuggestionEngine::undo_autocorrect`]).
//!
//! Everything is ordered with explicit tie-breaks (score, then length, then
//! the word's bytes; learned and vocabulary words in `BTreeMap`s), so the same input always
//! gives the same answer. A call walks a few thousand dictionary rows (see
//! `search.rs`) and allocates only its result; the first call parses the
//! list (a few milliseconds natively), so a keyboard can warm it with
//! [`SuggestionEngine::english`] before the user types.
//!
//! The dictionary and key geometry are kept apart from the strip so swipe
//! typing can decode a finger path against the same words later.

mod case;
mod common_words;
mod dictionary;
mod edit_cost;
mod engine;
#[doc(hidden)]
pub mod probe;
mod search;
mod sensitive_words;
mod word_set;

pub use engine::SuggestionEngine;

/// How a suggestion relates to the typed word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    /// The typed letters are the start of this word.
    Completion,
    /// This word is what the typed letters most likely meant.
    Correction,
}

/// One word for the suggestion strip, already in the typed word's case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub word: String,
    pub kind: SuggestionKind,
}

/// The engine's answer for one typed word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    /// Up to [`MAX_SUGGESTIONS`] words, best first. When `autocorrect` is
    /// set it is the first item. The typed word itself is never listed.
    pub items: Vec<Suggestion>,
    /// The word to put in place of the typed one when the user ends it with
    /// a space or punctuation, if the engine is confident it is a typo.
    pub autocorrect: Option<String>,
}

/// Most words the strip shows.
pub const MAX_SUGGESTIONS: usize = 3;
/// Longest word the engine learns or considers, in bytes.
const MAX_WORD_BYTES: usize = 48;
/// How much cheaper the best correction must be than the next before
/// autocorrect trusts it.
const AUTOCORRECT_MARGIN: u16 = 2;
/// Most edit cost at which a capitalised word (a name, "Mrs") replaces a
/// word typed in lower case: people type names capitalised, so only a single
/// cheap slip ("kevni") is trusted to be one; the strip still offers others.
const LOWER_CASE_NAME_MAX_COST: u16 = 5;
/// Ranking cost of a completion on top of its frequency: finishing a word
/// is less certain than a word the typed letters already spell.
const COMPLETION_COST: u16 = 3;

/// Most edit cost autocorrect accepts for a typed word of `len` letters:
/// one cheap slip in a short word, up to two mistakes in a long one.
fn autocorrect_limit(len: usize) -> u16 {
    match len {
        0 | 1 => 0,
        2 => 5,
        3 => 8,
        4 | 5 => 10,
        6 | 7 => 15,
        _ => 20,
    }
}

/// Most edit cost a correction offered in the strip may have.
fn suggestion_limit(len: usize) -> u16 {
    (autocorrect_limit(len) + 5).min(20)
}

/// The text after the last whitespace in `text_before_caret`: the token
/// the keyboard asks about.
pub fn word_before_caret(text_before_caret: &str) -> &str {
    let start = text_before_caret
        .rfind(char::is_whitespace)
        .map(|i| {
            i + text_before_caret[i..]
                .chars()
                .next()
                .map_or(1, char::len_utf8)
        })
        .unwrap_or(0);
    &text_before_caret[start..]
}

/// A candidate before case is applied: a dictionary word (`word`) or one
/// from a [`word_set::WordSet`] (`owned`).
pub(crate) struct Found {
    score: u16,
    cost: u16,
    word: &'static str,
    owned: Option<String>,
    kind: SuggestionKind,
}

impl Found {
    fn spelling(&self) -> &str {
        self.owned.as_deref().unwrap_or(self.word)
    }

    /// Ordering key: score, then lower case before capitals ("will" before
    /// the name "Will"), then length, then the spelling's bytes.
    fn rank(&self) -> (u16, bool, usize, &[u8]) {
        let spelling = self.spelling();
        (
            self.score,
            spelling.bytes().any(|b| b.is_ascii_uppercase()),
            spelling.len(),
            spelling.as_bytes(),
        )
    }
}
