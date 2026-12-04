//! What counts as a word the engine may touch, and carrying the typed word's
//! capitals over to a suggestion the way a phone does.
//!
//! A token is a plain word only when it is letters with apostrophes inside
//! it. Anything else (digits, `=`, `.`, `_`, `/`, `-`) is a part name, a
//! formula or a number in a CAD app, and the engine leaves it alone.
//! Capitals inside a word ("MatterCAD", "iPhone") mark a name too: such a
//! word is never corrected, only completed.

/// How the typed word is capitalised.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CasePattern {
    Lower,
    /// First letter capital, the rest lower ("Teh").
    Title,
    /// Two or more letters, all capitals ("TEH").
    Upper,
    /// Capitals elsewhere ("MatterCAD", "iPhone").
    Mixed,
}

pub fn case_pattern(word: &str) -> CasePattern {
    let letters: Vec<char> = word.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    let uppers = letters.iter().filter(|c| c.is_ascii_uppercase()).count();
    if uppers == 0 {
        CasePattern::Lower
    } else if uppers == letters.len() && letters.len() >= 2 {
        CasePattern::Upper
    } else if uppers == 1 && letters.first().is_some_and(|c| c.is_ascii_uppercase()) {
        CasePattern::Title
    } else {
        CasePattern::Mixed
    }
}

/// Whether `token` is a plain word: ASCII letters, with apostrophes only
/// between letters or at its end ("don't", "dogs'"), at most 48 bytes.
pub fn is_plain_word(token: &str) -> bool {
    let bytes = token.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 48
        && bytes[0].is_ascii_alphabetic()
        && bytes.iter().all(|&b| b.is_ascii_alphabetic() || b == b'\'')
}

/// `word` as the dictionary or learned set spells it, carried into the
/// typed word's case: "Teh" gives "The", "TEH" gives "THE". A word spelled
/// with capitals ("I", "Monday", "MatterCAD") keeps them unless the typed
/// word is all capitals.
pub fn apply_case(typed: CasePattern, word: &str) -> String {
    let word_has_capitals = word.bytes().any(|b| b.is_ascii_uppercase());
    match typed {
        CasePattern::Upper => word.to_ascii_uppercase(),
        CasePattern::Title if !word_has_capitals => {
            let mut out = String::with_capacity(word.len());
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                out.push(first.to_ascii_uppercase());
            }
            out.extend(chars);
            out
        }
        _ => word.to_string(),
    }
}
