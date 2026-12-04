//! Words the keyboard never puts in front of the user on its own:
//! profanity, sexual terms and slurs from the embedded list.
//!
//! The list is hand-curated for this crate. A word here is never an
//! autocorrect target and never offered in the suggestion strip, as a
//! completion or a correction, so a slip of the finger never turns into an
//! insult ("biych", "nigg"). It stays a known word, so typed on purpose it is
//! never corrected away, and a learned or app-supplied word with the same
//! spelling is offered as usual (`engine.rs` only filters dictionary words).
//! Lower-case forms are matched without regard to case.
//!
//! The words are stored ROT13-encoded so they don't turn up in searches of
//! the source; [`sensitive_words`] decodes them once. Add every inflection
//! the dictionary has: words are matched whole, never by prefix ("cocktail",
//! "Dickens" and "assume" are fine).

use std::collections::BTreeSet;
use std::sync::OnceLock;

/// ROT13 of the curated words, grouped by kind.
#[rustfmt::skip]
const ENCODED: &[&str] = &[
    // Profanity and insults.
    "nff", "nffrf", "nffubyr", "nffubyrf", "onfgneq", "onfgneqf", "ovgpu", "ovgpurq", "ovgpurf",
    "ovgpuvre", "ovgpuvrfg", "ovgpuvat", "ovgpul", "ohyyfuvg", "ohyyfuvgf", "ohyyfuvggrq",
    "ohyyfuvggvat", "penc", "penccrq", "penccvre", "penccvrfg", "penccvat", "penccl", "pencf",
    "phag", "phagf", "qnza", "qnzarq", "qnzavat", "qnzaf", "tbqqnza", "tbqqnzarq", "qvpx", "qvpxf",
    "shpx", "shpxrq", "shpxre", "shpxref", "shpxvat", "shpxf", "zbgureshpxre", "zbgureshpxref",
    "zbgureshpxvat", "cvff", "cvffrq", "cvffrf", "cvffvat", "cevpx", "cevpxf", "fuvg", "fuvgf",
    "fuvggvre", "fuvggvrfg", "fuvggvat", "fuvggl", "gheq", "gheqf", "wnpxnff", "wnpxnffrf",
    "ohttre", "ohttref", "qbhpur", "qbhpurf", "sneg", "snegrq", "snegvat", "snegf", "pbpx",
    "pbpxf",
    // Sexual terms.
    "nany", "nahf", "nahfrf", "obare", "obaref", "obbo", "obbof", "obbovrf", "pyvg", "pyvgf",
    "pyvgbevf", "pyvgbevfrf", "pyvgbeny", "phz", "phzf", "phzzvat", "rerpgvba", "rerpgvbaf",
    "ubeal", "znfgheongr", "znfgheongrq", "znfgheongrf", "znfgheongvat", "znfgheongvba",
    "alzcubznavn", "alzcubznavnp", "alzcubznavnpf", "betnfz", "betnfzf", "betnfzvp", "cravf",
    "cravfrf", "cbea", "cbeab", "chffl", "chffvrf", "encr", "encrq", "encrf", "encvat", "encvfg",
    "encvfgf", "zbyrfg", "zbyrfgrq", "zbyrfgre", "zbyrfgref", "zbyrfgvat", "zbyrfgf", "fpebghz",
    "frzra", "fyhg", "fyhgf", "fyhggvfu", "fbqbzvgr", "fbqbzvgrf", "fbqbzl", "grfgvpyr",
    "grfgvpyrf", "gvg", "gvgf", "intvan", "intvanr", "intvany", "juber", "juberf", "juberubhfr",
    "juberubhfrf",
    // Slurs.
    "puvax", "puvaxf", "pbba", "pbbaf", "qlxr", "qlxrf", "snt", "snttrq", "snttvat", "sntf",
    "snttbg", "snttbgf", "sntbg", "sntbgf", "tbbx", "tbbxf", "tlc", "tlccrq", "tlccvat", "tlcf",
    "zvqtrg", "zvqtrgf", "arteb", "artebrf", "artebvq", "artebvqf", "artebf", "avttn", "avttnf",
    "avttnm", "avttre", "avttref", "ergneq", "ergneqrq", "ergneqf", "fcnfgvp", "fcnfgvpf",
    "jrgonpx", "jrgonpxf",
    "zhynggb", "zhynggbrf", "erqfxva", "erqfxvaf", "fdhnj", "fdhnjf", "fulybpx", "fulybpxvna",
];

fn rot13(c: char) -> char {
    match c {
        'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
        'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
        _ => c,
    }
}

/// The curated words, decoded, in lower case.
pub fn sensitive_words() -> &'static BTreeSet<String> {
    static WORDS: OnceLock<BTreeSet<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        ENCODED
            .iter()
            .map(|w| {
                w.chars()
                    .map(rot13)
                    .collect::<String>()
                    .to_ascii_lowercase()
            })
            .collect()
    })
}
