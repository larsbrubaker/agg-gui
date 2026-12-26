//! [`TextShapeHints`]: the script and direction a shaping takes, for text
//! drawn or measured a piece at a time.
//!
//! rustybuzz (like HarfBuzz) takes a shaping's script from the first
//! character of its text whose script is not Common, Inherited or Unknown,
//! and its direction from that script. A piece of a longer text (a window of
//! a long `TextArea` row measured on its own, the cut of it that is drawn) can
//! start in another script than the whole: it is then shaped under that
//! script's shaper and language system, and can lose or gain contextual
//! forms (a code font's `->` ligature), change width where those forms do,
//! and, starting in right-to-left text, run the other way. Shaping every
//! piece with the hints of the whole ([`TextShapeHints::of_text`]) shapes it
//! as the whole is.
//!
//! A shaping runs in one direction: agg-gui does not split a line into runs
//! of one direction each (the Unicode bidirectional algorithm), so a line
//! that starts in right-to-left text is drawn right to left as a whole, its
//! Latin words and digits backwards. Text whose characters must be seen in
//! the order they are written, whatever it holds (a command, a path, an
//! address), is shaped with [`TextShapeHints::left_to_right`] instead.
//!
//! The hints reach the shaper through the hinted entry points:
//! [`DrawCtx::fill_text_with`](crate::DrawCtx::fill_text_with) and
//! [`DrawCtx::measure_text_with`](crate::DrawCtx::measure_text_with),
//! [`measure_advance_with`](super::measure_advance_with),
//! [`with_shaped_glyphs_with`](super::with_shaped_glyphs_with) (the shape
//! cache keys on them, `shape_cache.rs`) and the crate's `PenShaper`. Default
//! hints leave both to the text, exactly as the unhinted entry points do.

use rustybuzz::{Direction, Script, UnicodeBuffer};

/// The writing direction a shaping runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextDirection {
    /// Left to right (Latin, Greek, Cyrillic, CJK, ...).
    LeftToRight,
    /// Right to left (Hebrew, Arabic, ...): the glyphs come out in visual
    /// order, last character first.
    RightToLeft,
}

/// A script, by its four-letter ISO 15924 tag (`*b"Latn"`, `*b"Grek"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextScript([u8; 4]);

impl TextScript {
    /// Latin (`Latn`).
    pub const LATIN: Self = Self(*b"Latn");
    /// Greek (`Grek`).
    pub const GREEK: Self = Self(*b"Grek");
    /// Cyrillic (`Cyrl`).
    pub const CYRILLIC: Self = Self(*b"Cyrl");
    /// Han, the CJK ideographs (`Hani`).
    pub const HAN: Self = Self(*b"Hani");
    /// Hangul (`Hang`).
    pub const HANGUL: Self = Self(*b"Hang");
    /// Hebrew (`Hebr`).
    pub const HEBREW: Self = Self(*b"Hebr");
    /// Arabic (`Arab`).
    pub const ARABIC: Self = Self(*b"Arab");

    /// The script with ISO 15924 tag `tag`, such as `*b"Cyrl"`. The case is
    /// not significant; a tag the shaper does not know shapes as an unknown
    /// script, and an all-zero tag means none: the script is guessed from
    /// the text, as a `None` script in [`TextShapeHints`] is.
    pub const fn from_iso15924(tag: [u8; 4]) -> Self {
        Self(tag)
    }

    /// This script's ISO 15924 tag, as it was given.
    pub const fn iso15924(self) -> [u8; 4] {
        self.0
    }

    /// The shaper's script; `None` for an all-zero tag, which leaves the
    /// script to the text.
    fn to_rustybuzz(self) -> Option<Script> {
        Script::from_iso15924_tag(ttf_parser::Tag::from_bytes(&self.0))
    }

    /// The script of rustybuzz's `script`.
    fn from_rustybuzz(script: Script) -> Self {
        Self(script.tag().to_bytes())
    }
}

/// How to shape a piece of text: the script and direction to shape it under
/// instead of those the piece would take from its own characters (see the
/// module docs). A `None` field is left to the text; the default hints leave
/// both, shaping exactly as the unhinted calls do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct TextShapeHints {
    /// The script to shape under; `None` takes it from the text.
    pub script: Option<TextScript>,
    /// The direction to shape in; `None` takes it from the script.
    pub direction: Option<TextDirection>,
}

/// Characters looked at per shaping buffer while searching for the first
/// one with a script of its own ([`first_strong`]).
const SCAN_CHUNK: usize = 64;

#[cfg(test)]
thread_local! {
    /// Bytes [`first_strong`] read on this thread (tests: a keystroke in a
    /// long line with no letter does not look for one through the line).
    static SCANNED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Bytes the search for a text's deciding character read on this thread
/// (tests only).
#[cfg(test)]
pub(crate) fn hint_scan_bytes() -> u64 {
    SCANNED.with(std::cell::Cell::get)
}

/// Note `n` bytes read by [`first_strong`] (tests only).
fn note_scanned(n: usize) {
    #[cfg(test)]
    SCANNED.with(|c| c.set(c.get() + n as u64));
    #[cfg(not(test))]
    let _ = n;
}

impl TextShapeHints {
    /// Hints of `script` and `direction`.
    pub const fn new(script: Option<TextScript>, direction: Option<TextDirection>) -> Self {
        Self { script, direction }
    }

    /// The script and direction a shaping of all of `text` takes for
    /// itself: the script of its first character that has one of its own
    /// (not Common, Inherited or Unknown), and that script's direction; with
    /// no such character no script and left to right. Shaping any piece of
    /// `text` with these hints shapes it under the script and direction of
    /// the whole. Reads `text` up to that character.
    pub fn of_text(text: &str) -> Self {
        Self::of_text_decided(text).0
    }

    /// [`of_text`](Self::of_text) and the byte of the character that decided
    /// it (`None` when `text` has none): hints of a text an edit leaves alone
    /// up to that byte stand.
    pub(crate) fn of_text_decided(text: &str) -> (Self, Option<usize>) {
        match first_strong(text, |_| true) {
            Some((at, script)) => {
                let hints = Self::new(
                    Some(TextScript::from_rustybuzz(script)),
                    Some(direction_of(script)),
                );
                (hints, Some(at))
            }
            None => (Self::new(None, Some(TextDirection::LeftToRight)), None),
        }
    }

    /// Hints that draw all of `text` from left to right in the order its
    /// characters are written, whatever it starts with.
    ///
    /// Text that runs left to right anyway gets the default hints, and is
    /// shaped exactly as it is without any. Text that would run right to left
    /// is shaped left to right under the script of its first letter that is
    /// written that way (`rm` in `\u{5D0} rm -rf`), or as text of no script
    /// when it has none, so the letters, digits and punctuation in it read as
    /// they do on their own. Right-to-left letters in it are drawn the way
    /// they already are in a line that starts with a Latin letter: in written
    /// order too, first letter leftmost, and Arabic ones unjoined. That shows
    /// what the text consists of; it is not how such a word is typeset.
    ///
    /// Reads `text` up to the letter that decides. The hints are those of a
    /// line: take them of each line of a longer text.
    pub fn left_to_right(text: &str) -> Self {
        if Self::of_text(text).direction != Some(TextDirection::RightToLeft) {
            return Self::default();
        }
        let ltr = |script| direction_of(script) == TextDirection::LeftToRight;
        let script = first_strong(text, ltr).map_or(rustybuzz::script::COMMON, |(_, s)| s);
        Self::new(
            Some(TextScript::from_rustybuzz(script)),
            Some(TextDirection::LeftToRight),
        )
    }

    /// Whether a shaping under these hints is certainly left to right under
    /// rustybuzz's default shaper, whose features the one-advance sum of
    /// ASCII text is proven over (`pen_shaper.rs`): the direction is not
    /// right to left, and the script is none (or an all-zero tag, left to
    /// the text), or one the default shaper serves left to right (Latin,
    /// Greek, Cyrillic, Han, kana, Bopomofo, Common, Inherited, Unknown).
    /// Any other script may take a shaper of its own (Arabic, Hebrew,
    /// Hangul, the Indic scripts, the universal shaper), which applies
    /// features of its own, or run right to left.
    pub(crate) fn default_ltr_shaping(&self) -> bool {
        const DEFAULT_LTR: [&[u8; 4]; 9] = [
            b"latn", b"grek", b"cyrl", b"hani", b"hira", b"kana", b"bopo", b"zyyy", b"zinh",
        ];
        let script_ok = self.script.is_none_or(|s| {
            let tag = s.0.map(|b| b.to_ascii_lowercase());
            tag == [0; 4] || tag == *b"zzzz" || DEFAULT_LTR.contains(&&tag)
        });
        script_ok && self.direction != Some(TextDirection::RightToLeft)
    }

    /// Whether these hints leave both script and direction to the text.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Set the hinted script and direction on `buffer`, before shaping it.
    pub(crate) fn apply(&self, buffer: &mut UnicodeBuffer) {
        if let Some(script) = self.script.and_then(TextScript::to_rustybuzz) {
            buffer.set_script(script);
        }
        match self.direction {
            Some(TextDirection::LeftToRight) => buffer.set_direction(Direction::LeftToRight),
            Some(TextDirection::RightToLeft) => buffer.set_direction(Direction::RightToLeft),
            None => {}
        }
    }
}

/// The direction rustybuzz shapes text of `script` in.
fn direction_of(script: Script) -> TextDirection {
    let mut buffer = UnicodeBuffer::new();
    buffer.set_script(script);
    buffer.guess_segment_properties();
    match buffer.direction() {
        Direction::RightToLeft => TextDirection::RightToLeft,
        _ => TextDirection::LeftToRight,
    }
}

/// The byte and script of the first character of `text` whose script is
/// not Common, Inherited or Unknown and is one `accept` takes: with any
/// taken, the one rustybuzz takes a shaping's script from. ASCII is decided
/// here (letters are Latin, everything else Common); other characters a chunk
/// at a time through rustybuzz's own guess, then one at a time within the
/// chunk that has one.
fn first_strong(text: &str, accept: impl Fn(Script) -> bool) -> Option<(usize, Script)> {
    let mut buffer = UnicodeBuffer::new();
    // The script `accept` last turned down: a run of it is asked about once.
    let mut refused = rustybuzz::script::UNKNOWN;
    let mut chars = text.char_indices().peekable();
    while let Some(&(at, c)) = chars.peek() {
        if c.is_ascii() {
            chars.next();
            note_scanned(1);
            if c.is_ascii_alphabetic() && accept(rustybuzz::script::LATIN) {
                return Some((at, rustybuzz::script::LATIN));
            }
            continue;
        }
        let chunk: Vec<(usize, char)> = chars.by_ref().take(SCAN_CHUNK).collect();
        note_scanned(chunk.iter().map(|(_, c)| c.len_utf8()).sum());
        buffer.clear();
        for &(_, c) in &chunk {
            buffer.add(c, 0);
        }
        buffer.guess_segment_properties();
        if buffer.script() == rustybuzz::script::UNKNOWN {
            continue;
        }
        for (at, c) in chunk {
            buffer.clear();
            buffer.add(c, 0);
            buffer.guess_segment_properties();
            let script = buffer.script();
            if script == rustybuzz::script::UNKNOWN || script == refused {
                continue;
            }
            if accept(script) {
                return Some((at, script));
            }
            refused = script;
        }
    }
    None
}
