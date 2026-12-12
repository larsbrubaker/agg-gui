//! Internal helpers for `TextField`: UTF-8 navigation, word boundaries,
//! hit-test geometry, shared edit state (and the room a text area's buffer
//! keeps for edits, [`text_buffer_capacity`]), and the undo command type.

use std::cell::RefCell;
use std::rc::Rc;

use crate::text::measure_advance;
use crate::text::Font;
use crate::undo::UndoRedoCommand;

use super::text_caret_navigation::{index_of_next_token, index_of_previous_token};

// ---------------------------------------------------------------------------
// UTF-8 boundary helpers
// ---------------------------------------------------------------------------

pub fn prev_char_boundary(s: &str, byte_pos: usize) -> usize {
    let mut pos = byte_pos;
    loop {
        if pos == 0 {
            return 0;
        }
        pos -= 1;
        if s.is_char_boundary(pos) {
            return pos;
        }
    }
}

/// `byte_pos` clamped to `s` and moved back to a character boundary.
pub fn floor_char_boundary(s: &str, byte_pos: usize) -> usize {
    let mut pos = byte_pos.min(s.len());
    while !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

pub fn next_char_boundary(s: &str, byte_pos: usize) -> usize {
    let mut pos = byte_pos + 1;
    while pos <= s.len() {
        if s.is_char_boundary(pos) {
            return pos;
        }
        pos += 1;
    }
    s.len()
}

// ---------------------------------------------------------------------------
// Word-boundary helpers
// ---------------------------------------------------------------------------

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Ctrl+Right: the byte offset of the start of the next token, as C#'s
/// `IndexOfNextToken` places it (see [`super::text_caret_navigation`]).
pub fn next_word_boundary(s: &str, pos: usize) -> usize {
    let char_pos = s[..pos].chars().count();
    char_to_byte(s, index_of_next_token(s, char_pos))
}

/// Ctrl+Left: the byte offset of the start of the previous token, as C#'s
/// `IndexOfPreviousToken` places it.
pub fn prev_word_boundary(s: &str, pos: usize) -> usize {
    let char_pos = s[..pos].chars().count();
    char_to_byte(s, index_of_previous_token(s, char_pos))
}

/// The byte offset of character `index` (the end for an index past it).
fn char_to_byte(s: &str, index: usize) -> usize {
    s.char_indices().nth(index).map_or(s.len(), |(i, _)| i)
}

/// Returns `[start, end)` byte range of the word under `byte_pos`
/// (used for double-click word selection).
pub fn word_range_at(s: &str, byte_pos: usize) -> (usize, usize) {
    let anchor_class = is_word_char(s[byte_pos..].chars().next().unwrap_or(' '));
    // walk back
    let start = {
        let mut p = byte_pos;
        while p > 0 {
            let prev = prev_char_boundary(s, p);
            let c = s[prev..p].chars().next().unwrap_or(' ');
            if is_word_char(c) != anchor_class {
                break;
            }
            p = prev;
        }
        p
    };
    // walk forward
    let end = {
        let mut p = byte_pos;
        for (_, c) in s[byte_pos..].char_indices() {
            if is_word_char(c) != anchor_class {
                break;
            }
            p += c.len_utf8();
        }
        p
    };
    (start, end)
}

/// Returns the `[start, end)` byte range of the *logical* line (paragraph)
/// containing `byte_pos` — everything between the surrounding `\n`s, excluding
/// the newlines themselves. Used for triple-click line selection in the
/// multiline editors. "Logical" means the source paragraph, not a soft-wrapped
/// visual line, so a triple-click grabs the whole paragraph even when it wraps.
pub fn paragraph_range_at(s: &str, byte_pos: usize) -> (usize, usize) {
    let pos = byte_pos.min(s.len());
    let start = s[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end = s[pos..].find('\n').map(|i| pos + i).unwrap_or(s.len());
    (start, end)
}

// ---------------------------------------------------------------------------
// X-coordinate ↔ byte-offset
// ---------------------------------------------------------------------------

/// Byte offset of the character boundary closest to `target_x` in rendered text.
pub fn byte_at_x(font: &Font, text: &str, font_size: f64, target_x: f64) -> usize {
    if target_x <= 0.0 {
        return 0;
    }
    let mut prev_x = 0.0f64;
    let mut prev_pos = 0usize;
    for (i, c) in text.char_indices() {
        let x = measure_advance(font, &text[..i], font_size);
        let mid = (prev_x + x) * 0.5;
        if target_x < mid {
            return prev_pos;
        }
        prev_x = x;
        prev_pos = i;
        let _ = c;
    }
    let total = measure_advance(font, text, font_size);
    let mid = (prev_x + total) * 0.5;
    if target_x < mid {
        prev_pos
    } else {
        text.len()
    }
}

// ---------------------------------------------------------------------------
// Shared edit state
// ---------------------------------------------------------------------------

/// Most bytes of room a buffer is given past its text ([`text_buffer_capacity`]).
const MAX_HEADROOM: usize = 16 << 20;

/// The capacity a text area's buffer of `len` bytes is given: an eighth
/// more, at most 16 MB. A `String` that is exactly full doubles on its first
/// insert (another 100 MB for a 100 MB file, and a copy of it); with room,
/// typing grows it in place until the room runs out. Public for an app that
/// fills a buffer itself (reading a file straight into it) and so sizes it
/// before it knows the text; `reserve_text_headroom` and `text_with_headroom`
/// give a buffer this capacity from a text in hand.
pub fn text_buffer_capacity(len: usize) -> usize {
    len.saturating_add((len / 8).min(MAX_HEADROOM))
}

/// The mutable editing state shared between `TextField` and its undo commands.
///
/// `epoch` is a monotonically-increasing text-content revision. It lets a
/// widget that caches something derived from `text` (e.g. `TextArea`'s wrapped
/// visual lines) detect when the text was mutated *through a different owner of
/// the same shared handle* — the case where the widget's own internal
/// invalidation never ran. Bump it via [`note_text_change`](Self::note_text_change)
/// whenever `text` is modified through a shared reference; cursor/anchor-only
/// moves must NOT bump it (they don't affect wrapping). A write that skips it
/// is invisible to everything that watches the epoch: the wrap cache stays
/// stale, and a `TextArea`'s undo history (`TextAreaHistory`) neither records
/// it as a step nor notices the text moved under its last step.
#[derive(Clone, Default)]
pub struct TextEditState {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    pub epoch: u64,
}

impl TextEditState {
    /// Record that `text` changed: advances the content [`epoch`](Self::epoch).
    #[inline]
    pub fn note_text_change(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Sorted `[start, end)` byte range of the current selection, or `None`
    /// when the selection is empty (cursor == anchor).
    #[inline]
    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let lo = self.cursor.min(self.anchor);
        let hi = self.cursor.max(self.anchor);
        if hi > lo {
            Some((lo, hi))
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Undo command for text edits
// ---------------------------------------------------------------------------

/// Stores before/after snapshots of `TextEditState` and a shared reference
/// to the live state so that undo/redo can restore it.
pub struct TextEditCommand {
    pub name: &'static str,
    pub before: TextEditState,
    pub after: TextEditState,
    pub target: Rc<RefCell<TextEditState>>,
}

impl UndoRedoCommand for TextEditCommand {
    fn name(&self) -> &str {
        self.name
    }
    fn do_it(&mut self) {
        *self.target.borrow_mut() = self.after.clone();
    }
    fn undo_it(&mut self) {
        *self.target.borrow_mut() = self.before.clone();
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod word_line_tests {
    use super::{paragraph_range_at, word_range_at};

    #[test]
    fn word_range_selects_alnum_run() {
        let s = "hello world";
        // Click inside "hello".
        assert_eq!(word_range_at(s, 2), (0, 5));
        // Click inside "world".
        assert_eq!(word_range_at(s, 8), (6, 11));
    }

    #[test]
    fn word_range_stops_at_punctuation() {
        let s = "foo.bar";
        // "foo" and "bar" are separate words; the '.' is its own run.
        assert_eq!(word_range_at(s, 1), (0, 3));
        assert_eq!(word_range_at(s, 5), (4, 7));
        // Clicking on the punctuation selects just the punctuation run.
        assert_eq!(word_range_at(s, 3), (3, 4));
    }

    #[test]
    fn word_range_at_word_edge() {
        let s = "cat dog";
        // Right at the boundary between "cat" and the space: the char at the
        // click position is the space, so the whitespace run is selected.
        assert_eq!(word_range_at(s, 3), (3, 4));
        // One byte earlier is still inside "cat".
        assert_eq!(word_range_at(s, 2), (0, 3));
    }

    #[test]
    fn word_range_includes_underscore() {
        let s = "snake_case here";
        assert_eq!(word_range_at(s, 3), (0, 10));
    }

    #[test]
    fn paragraph_range_single_line() {
        let s = "just one line";
        assert_eq!(paragraph_range_at(s, 4), (0, s.len()));
    }

    #[test]
    fn paragraph_range_middle_line() {
        let s = "first\nsecond\nthird";
        // Offset 8 is inside "second".
        assert_eq!(paragraph_range_at(s, 8), (6, 12));
    }

    #[test]
    fn paragraph_range_last_line_no_trailing_newline() {
        let s = "a\nbb\nccc";
        assert_eq!(paragraph_range_at(s, 7), (5, 8));
    }

    #[test]
    fn paragraph_range_on_blank_line() {
        let s = "a\n\nb";
        // Offset 2 is the empty line between the two newlines.
        assert_eq!(paragraph_range_at(s, 2), (2, 2));
    }
}

#[cfg(test)]
mod floor_char_boundary_tests {
    use super::floor_char_boundary;

    #[test]
    fn floor_char_boundary_clamps_and_steps_back_into_whole_characters() {
        let s = "héllo"; // é is two bytes: 1..3
        assert_eq!(floor_char_boundary(s, 0), 0);
        assert_eq!(floor_char_boundary(s, 1), 1);
        assert_eq!(floor_char_boundary(s, 2), 1, "inside é");
        assert_eq!(floor_char_boundary(s, 3), 3);
        assert_eq!(floor_char_boundary(s, 6), 6);
        assert_eq!(floor_char_boundary(s, 99), 6, "past the end");
        assert_eq!(floor_char_boundary("", 5), 0);
    }
}
