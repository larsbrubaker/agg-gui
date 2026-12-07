//! The embedded English word list the suggestion engine searches.
//!
//! `assets/dictionaries/en.words` holds 72,657 words (730,703 bytes, about
//! 226 KB gzipped) from SCOWL 2020.12.07 (wordlist.aspell.net; its notice is
//! in the crate's `THIRD_PARTY_NOTICES.md`): English and American words,
//! capitalised words, people's and places' names, contractions and
//! abbreviations ("mm", "kg", "etc", "Mac"). Each line is a band digit and a
//! word: band `0` is SCOWL size 10 (the most common words), `1` size 20, `2`
//! size 35, `3` size 40 and `4` size 50. Lines are sorted by the word's ASCII
//! lower case, bytewise, then by the word itself, so every word that starts
//! with a given prefix sits in one run that a binary search finds and a walk
//! in order shares its prefix with the word before it (what lets
//! [`super::search`] treat the array as a trie with no extra memory).
//!
//! Only letters and apostrophes are kept. Possessives (`'s`) are kept from
//! size 10 only, apart from the `'s` contractions in
//! `common_words::S_CONTRACTIONS` ("what's", "how's"), kept from every size;
//! any other `'s` word, and a plural possessive (`dogs'`), counts as known
//! when its stem does (see `SuggestionEngine::is_known`). Two common
//! contractions SCOWL lists only in larger sizes, "that'll" and "what'd", are
//! added at size 35.
//!
//! The file is made from SCOWL's `final/` directory with (POSIX shell, `LC_ALL=C`):
//!
//! ```text
//! { b=0; for s in 10 20 35 40 50; do
//!   for f in english-words.$s american-words.$s english-upper.$s \
//!            english-proper-names.$s american-proper-names.$s english-contractions.$s \
//!            english-abbreviations.$s; do
//!     [ -f $f ] && iconv -f ISO-8859-1 -t UTF-8 $f | grep -E "^[A-Za-z']+\$" \
//!       | awk -v b=$b -v q="'" 'BEGIN {
//!           n = split("he she it that what who where here there how when why let", w, " ")
//!           for (i = 1; i <= n; i++) keep[w[i] q "s"] = 1
//!         }
//!         b == 0 || substr($0, length($0) - 1) != q "s" || keep[$0] {
//!           print tolower($0) "\t" b "\t" $0
//!         }'
//!   done; b=$((b+1))
//! done
//! grep -xhE "that'll|what'd" english-contractions.60 english-contractions.95 \
//!   | awk '{print tolower($0) "\t2\t" $0}'
//! } | sort -t "$(printf '\t')" -k1,1 -k3,3 -k2,2n | awk -F '\t' '!seen[$3]++ {print $2 $3}'
//! ```
//!
//! Lines end with LF; a CRLF ending (a Windows checkout made with
//! `core.autocrlf=true`) reads the same, so no word carries a carriage
//! return whichever way the file was checked out.
//!
//! The list is parsed once, on first use, into line offsets (4 bytes a word)
//! and a frequency penalty per word (1 byte); the text itself stays in the
//! binary's read-only data.

use std::cmp::Ordering;
use std::sync::OnceLock;

use super::common_words::{COMMON_WORDS, S_CONTRACTIONS};
use super::sensitive_words::sensitive_words;

static EN_WORDS: &[u8] = include_bytes!("../../../../assets/dictionaries/en.words");

/// The parsed word list: one entry per line of [`EN_WORDS`].
pub struct Dictionary {
    data: &'static [u8],
    /// Byte offset of each word (after its band digit).
    starts: Vec<u32>,
    /// Byte length of each word.
    lens: Vec<u8>,
    /// How much less likely each word is than the most common ones; lower is
    /// more common (see [`penalty_for_band`]).
    penalties: Vec<u8>,
    /// Whether each word is in `sensitive_words.rs`: never offered unasked.
    sensitive: Vec<bool>,
}

/// Frequency penalty of a SCOWL band, in edit-cost units: a word one band
/// rarer has to be about a quarter of a mistake closer to win.
fn penalty_for_band(band: u8) -> u8 {
    match band {
        0 => 4,
        1 => 6,
        2 => 9,
        3 => 11,
        _ => 13,
    }
}

/// Frequency penalty of a learned word: the user has typed it, so it ranks
/// above every word of the top band but the most common few dozen.
pub const LEARNED_PENALTY: u8 = 3;

/// Frequency penalty of a vocabulary word (supplied by the app, or a chat
/// word): as common as the list's top band.
pub const VOCABULARY_PENALTY: u8 = 4;

/// Compares `word`'s lower case with `key` (already lower case) bytewise.
pub fn cmp_lower(word: &[u8], key: &[u8]) -> Ordering {
    for (a, b) in word.iter().zip(key) {
        match a.to_ascii_lowercase().cmp(b) {
            Ordering::Equal => {}
            other => return other,
        }
    }
    word.len().cmp(&key.len())
}

/// Whether `word`'s lower case starts with `prefix` (already lower case).
pub fn starts_with_lower(word: &[u8], prefix: &[u8]) -> bool {
    word.len() >= prefix.len()
        && word
            .iter()
            .zip(prefix)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

impl Dictionary {
    /// The English list, parsed on first call.
    pub fn english() -> &'static Dictionary {
        static DICT: OnceLock<Dictionary> = OnceLock::new();
        DICT.get_or_init(|| Dictionary::parse(EN_WORDS))
    }

    /// A new parse of the English list, not the shared one: for measuring
    /// what the first use costs.
    pub fn parse_english() -> Dictionary {
        Dictionary::parse(EN_WORDS)
    }

    pub(super) fn parse(data: &'static [u8]) -> Dictionary {
        let mut starts = Vec::with_capacity(68_000);
        let mut lens = Vec::with_capacity(68_000);
        let mut penalties = Vec::with_capacity(68_000);
        let mut pos = 0usize;
        for raw_line in data.split(|&b| b == b'\n') {
            let line_start = pos;
            pos += raw_line.len() + 1;
            // A checkout that writes text with CRLF (Git on Windows with
            // `core.autocrlf`) embeds the file that way: the carriage return
            // ends the line, it is not part of the word.
            let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
            // A line is a band digit then at least one letter; the file is
            // generated, so anything else (the empty tail) is skipped.
            if line.len() < 2 || !line[0].is_ascii_digit() || line.len() > 256 {
                continue;
            }
            // Offsets fit u32: the embedded file is under 1 MB.
            starts.push((line_start + 1) as u32);
            lens.push((line.len() - 1) as u8);
            penalties.push(penalty_for_band(line[0] - b'0'));
        }
        let sensitive = vec![false; starts.len()];
        let mut dict = Dictionary {
            data,
            starts,
            sensitive,
            lens,
            penalties,
        };
        for word in sensitive_words() {
            for i in dict.exact(word.as_bytes()) {
                dict.sensitive[i] = true;
            }
        }
        for (rank, word) in COMMON_WORDS.iter().enumerate() {
            // The most common words rank by their place in the list, below
            // the band-0 penalty: 0 for the first 10, 1 to 25, 2 to 50, 3 after.
            let penalty = match rank {
                0..10 => 0,
                10..25 => 1,
                25..50 => 2,
                _ => 3,
            };
            let key = word.to_ascii_lowercase();
            let range = dict.prefix_range(key.as_bytes());
            for i in range {
                // The exact spelling only: "Good" and "Will" the names
                // keep their own band, below "good" and "will".
                if dict.word(i) == *word {
                    dict.penalties[i] = dict.penalties[i].min(penalty);
                }
            }
        }
        dict
    }

    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// The word at `index`, in the case the list spells it ("I", "Monday").
    pub fn word(&self, index: usize) -> &'static str {
        let start = self.starts[index] as usize;
        let bytes = &self.data[start..start + self.lens[index] as usize];
        // The file is ASCII (letters and apostrophes), so this never fails;
        // an empty word stands in rather than a panic if it ever did.
        std::str::from_utf8(bytes).unwrap_or("")
    }

    pub fn word_bytes(&self, index: usize) -> &'static [u8] {
        let start = self.starts[index] as usize;
        &self.data[start..start + self.lens[index] as usize]
    }

    /// Whether the word at `index` is profanity, a sexual term or a slur
    /// (`sensitive_words.rs`): known, but never suggested or autocorrected to.
    pub fn is_sensitive(&self, index: usize) -> bool {
        self.sensitive[index]
    }

    /// Whether the word at `index` is a noun's possessive ("word's"): known
    /// when typed, but never offered for a word typed without the apostrophe,
    /// where the plural is what was meant. The `'s` contractions in
    /// [`S_CONTRACTIONS`] ("what's") are not possessives.
    pub fn is_noun_possessive(&self, index: usize) -> bool {
        let word = self.word(index);
        word.len() > 2
            && word.is_char_boundary(word.len() - 2)
            && word[word.len() - 2..].eq_ignore_ascii_case("'s")
            && !S_CONTRACTIONS.iter().any(|c| c.eq_ignore_ascii_case(word))
    }

    pub fn penalty(&self, index: usize) -> u8 {
        self.penalties[index]
    }

    /// Indices of every word whose lower case starts with `prefix` (lower case).
    pub fn prefix_range(&self, prefix: &[u8]) -> std::ops::Range<usize> {
        let lo = self.partition(|w| cmp_lower(w, prefix) == Ordering::Less);
        if lo < self.len() && starts_with_lower(self.word_bytes(lo), prefix) {
            lo..self.end_of_prefix(lo, prefix)
        } else {
            lo..lo
        }
    }

    /// First index at or after `from` whose word doesn't start with `prefix`,
    /// given that the word at `from` does.
    pub fn end_of_prefix(&self, from: usize, prefix: &[u8]) -> usize {
        let (mut lo, mut hi) = (from, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if starts_with_lower(self.word_bytes(mid), prefix) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// Indices of the words whose lower case is exactly `key` (lower case):
    /// "may" and "May" are two entries.
    pub fn exact(&self, key: &[u8]) -> std::ops::Range<usize> {
        let lo = self.partition(|w| cmp_lower(w, key) == Ordering::Less);
        let hi = self.partition(|w| cmp_lower(w, key) != Ordering::Greater);
        lo..hi
    }

    fn partition(&self, pred: impl Fn(&[u8]) -> bool) -> usize {
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if pred(self.word_bytes(mid)) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }
}
