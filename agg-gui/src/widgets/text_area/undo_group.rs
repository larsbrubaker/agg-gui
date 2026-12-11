//! Which edits of a [`TextArea`](super::TextArea) share one undo step: the
//! coalescing rules the history in `undo_stack.rs` applies when it records
//! an edit.
//!
//! Consecutive typed characters extend the step the previous keystroke made,
//! as do consecutive Backspaces, and consecutive Deletes. A step ends at a
//! word boundary, following VS Code's rule:
//!
//! * a separator (whitespace or punctuation) typed after a word character
//!   starts a new step;
//! * the character typed right after the first separator of a run joins that
//!   step, so "this is" undoes to "this" and then to "" (the space and the
//!   word after it are one step);
//! * after two or more separators, the next word character starts a new step,
//!   so "a, b" undoes to "a, ", "a" and "".
//!
//! Letters, digits, `_` and the apostrophe are word characters, so "don't"
//! is one word (as in the rich editor's history). Backspace and Delete runs
//! do not split at words.
//!
//! Anything else ends the run and is a step of its own: a paste, Enter, Tab,
//! a cut, a word or selection delete, an input-method commit, a key-chord
//! edit, an outside change, undo and redo, and a pause of
//! [`GROUP_PAUSE`] or more between keystrokes (read from
//! [`crate::clock`], so tests can drive it). A caret move, click or selection
//! change also ends it: the area breaks the run when it moves the caret, and
//! the history breaks it when the caret or selection it finds before an edit
//! is not where the last one left it.
//!
//! The run state lives in the history (`undo_stack.rs`), so on a shared
//! [`TextAreaHistory`](super::TextAreaHistory) typing continues its step on
//! an area rebuilt in the middle of a word.

use std::time::Duration;

use web_time::Instant;

/// A pause between keystrokes at least this long ends the run.
pub(super) const GROUP_PAUSE: Duration = Duration::from_millis(1000);

/// What one recorded edit was, for coalescing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditKind {
    /// One character typed at a collapsed caret or over a selection.
    Typed(char),
    /// Backspace of one character at a collapsed caret.
    DeleteBackward,
    /// Delete of one character at a collapsed caret.
    DeleteForward,
    /// Every other edit: always a step of its own.
    Other,
}

/// Where in a typed run the last keystroke left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TypedRun {
    /// The last character was a word character.
    Word,
    /// The last character was the first separator after a word or the run's
    /// start.
    FirstSeparator,
    /// The last character was a second or later separator in a row.
    Separators,
}

/// The run the newest undo step belongs to, which the next edit may extend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Typed(TypedRun),
    DeleteBackward,
    DeleteForward,
}

/// An open run: what it is and when its last keystroke was recorded.
#[derive(Clone, Copy, Debug)]
pub(super) struct OpenGroup {
    run: Run,
    last_at: Instant,
}

impl OpenGroup {
    /// The run `kind` starts at `at` as a new step; `None` for an edit that
    /// nothing may extend.
    pub(super) fn start(kind: EditKind, at: Instant) -> Option<Self> {
        let run = match kind {
            EditKind::Typed(c) if is_word_char(c) => Run::Typed(TypedRun::Word),
            EditKind::Typed(_) => Run::Typed(TypedRun::FirstSeparator),
            EditKind::DeleteBackward => Run::DeleteBackward,
            EditKind::DeleteForward => Run::DeleteForward,
            EditKind::Other => return None,
        };
        Some(Self { run, last_at: at })
    }

    /// The run after `kind` extends this one at `at`, or `None` when `kind`
    /// must start a new step instead.
    pub(super) fn extend(self, kind: EditKind, at: Instant) -> Option<Self> {
        if at.saturating_duration_since(self.last_at) >= GROUP_PAUSE {
            return None;
        }
        let run = match (self.run, kind) {
            (Run::Typed(prev), EditKind::Typed(c)) => {
                let word = is_word_char(c);
                match (prev, word) {
                    (TypedRun::Word, true) => TypedRun::Word,
                    (TypedRun::Word, false) => return None,
                    (TypedRun::FirstSeparator, true) => TypedRun::Word,
                    (TypedRun::FirstSeparator, false) => TypedRun::Separators,
                    (TypedRun::Separators, true) => return None,
                    (TypedRun::Separators, false) => TypedRun::Separators,
                }
            }
            (Run::DeleteBackward, EditKind::DeleteBackward) => {
                return Some(Self {
                    run: self.run,
                    last_at: at,
                });
            }
            (Run::DeleteForward, EditKind::DeleteForward) => {
                return Some(Self {
                    run: self.run,
                    last_at: at,
                });
            }
            _ => return None,
        };
        Some(Self {
            run: Run::Typed(run),
            last_at: at,
        })
    }
}

/// Word characters for the typed-run rule: letters, digits, `_` and `'`.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}
