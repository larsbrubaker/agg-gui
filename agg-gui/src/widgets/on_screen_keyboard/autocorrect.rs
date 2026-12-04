//! Autocorrect on the on-screen keyboard: a word ended with a space,
//! punctuation or Enter is replaced by the engine's confident correction,
//! and Backspace right after takes the correction back.
//!
//! - **When**: the strip ([`super::strip`]) holds the suggestions for the
//!   word before the caret, and only on-screen typing fills it, never for a
//!   field with suggestions off, a password or the number pad, nor during a
//!   dictation. When they carry an `autocorrect` word and the user types a
//!   separator ([`is_separator`]: space, `. , ! ? ; :`, a closing quote,
//!   parenthesis or bracket) or Enter, the key queues
//!   [`CaretOp::Autocorrect`](super::caret_ops::CaretOp) in place of its
//!   own key (`pointer.rs`). The App (`widget/app/keyboard_caret.rs`)
//!   replaces the word and types the separator as one edit, so one undo
//!   gives back the typed word without the separator; Enter's correction is
//!   applied before Enter reaches the field, so a one-line field submits
//!   the corrected text. If the field no longer has the word there, the
//!   separator is typed as it is.
//! - **Taking it back**: Backspace pressed next, with no other key, tap,
//!   caret move or focus change in between, puts back the typed word and
//!   keeps the separator ("the " gives "teh "), and the engine learns the
//!   word so it is never corrected again ([`super::strip`]'s
//!   `undo_learned`, telling the app). Any other key on the keyboard drops
//!   the chance ([`forget`]); so does anything that moves the field's caret
//!   (checked as each frame starts, [`still_valid`]) or blanks the strip.
//!   After taking it back the strip is blank, as the caret sits after the
//!   separator, with no word before it. Enter's correction can't be taken
//!   back this way: Enter has moved on (a new line, a submitted field).

use std::cell::RefCell;

use crate::widget::TextSelection;

/// A correction just made, which Backspace can take back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Correction {
    /// The word the user typed.
    pub typed: String,
    /// The word put in its place.
    pub fix: String,
    /// The separator typed after it.
    pub separator: String,
    /// The field's selection right after the correction: anything that
    /// moves it drops the chance.
    pub selection: Option<TextSelection>,
}

thread_local! {
    static LAST: RefCell<Option<Correction>> = const { RefCell::new(None) };
}

/// Whether typing `c` ends a word, so a pending correction applies first.
pub(super) fn is_separator(c: char) -> bool {
    matches!(
        c,
        ' ' | '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}' | '"' | '\u{201D}'
    )
}

/// The typed word and its correction, when the strip's suggestions for the
/// word before the caret carry one.
pub(super) fn pending() -> Option<(String, String)> {
    let word = super::strip::current_word();
    let fix = super::strip::current_suggestions().autocorrect?;
    (!word.is_empty() && fix != word).then_some((word, fix))
}

/// The App made a correction: Backspace next takes it back.
pub(crate) fn note(correction: Correction) {
    LAST.with(|l| *l.borrow_mut() = Some(correction));
}

/// Take the correction Backspace would undo, if it is still the latest
/// input.
pub(super) fn take() -> Option<Correction> {
    LAST.with(|l| l.borrow_mut().take())
}

/// Another input came between: Backspace is a plain Backspace again.
pub(crate) fn forget() {
    LAST.with(|l| *l.borrow_mut() = None);
}

/// Whether a correction is waiting for a Backspace.
pub(crate) fn has_pending_undo() -> bool {
    LAST.with(|l| l.borrow().is_some())
}

/// As each frame starts: drop the chance when the focused field's
/// selection is no longer where the correction left it (a tap, an undo, the
/// app's edit).
pub(crate) fn still_valid(selection: Option<TextSelection>) {
    let moved = LAST.with(|l| {
        l.borrow()
            .as_ref()
            .is_some_and(|c| c.selection != selection)
    });
    if moved {
        forget();
    }
}
