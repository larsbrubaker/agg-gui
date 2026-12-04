//! What the focused field tells the on-screen keyboard about itself beyond
//! its input mode: what its Enter key does, whether a sentence starts with
//! a capital, whether it holds a secret (no voice input then), and whether
//! it wants word suggestions (the strip above the keys, `strip.rs`).
//!
//! The phone's keyboard draws Enter as the action it performs (a magnifier
//! in a search box, a check mark when it finishes the form, an arrow when
//! it moves to the next field) and capitalises only fields that hold
//! sentences. A widget reports both through
//! [`Widget::text_input_hints`](crate::widget::Widget::text_input_hints);
//! [`super::set_text_input_focused_with_hints`] stores them for the paint
//! pass (`paint.rs`) and the sentence-start rule ([`super`]).
//! The Enter key sends the same `Key::Enter` to the field whatever it
//! shows, and the field decides what Enter means (a one-line field applies
//! its value). For an action that finishes with the field
//! ([`EnterAction::puts_keyboard_away`]: Done, Search, Go) the key then puts
//! the keyboard away, the field losing its focus as with the hide chevron,
//! as the phone's done key does; `pointer.rs` does both. A new line, the next
//! or previous field and Send keep it up.

/// What pressing Enter does in the focused field, which decides the Enter
/// key's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnterAction {
    /// Starts a new line (multi-line text): the bent return arrow.
    #[default]
    Newline,
    /// Finishes editing the field (applies its value and puts the keyboard
    /// away): a check mark.
    Done,
    /// Runs a search: a magnifier.
    Search,
    /// Moves to the next field: a right arrow.
    Next,
    /// Moves to the previous field: a left arrow.
    Previous,
    /// Opens or follows what was typed (an address, a command): an arrow
    /// into a bar.
    Go,
    /// Sends a message: a paper plane.
    Send,
}

impl EnterAction {
    /// Whether the Enter key puts the keyboard away after the field takes
    /// Enter: `true` for the actions that finish with the field (Done
    /// applies a value, Search and Go show a result the keyboard would
    /// cover). A new line keeps typing, Next and Previous move on to another
    /// field, and Send leaves the conversation open for the next message.
    pub fn puts_keyboard_away(self) -> bool {
        match self {
            EnterAction::Done | EnterAction::Search | EnterAction::Go => true,
            EnterAction::Newline
            | EnterAction::Next
            | EnterAction::Previous
            | EnterAction::Send => false,
        }
    }
}

/// The focused field's hints for the on-screen keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextInputHints {
    /// What Enter does; picks the Enter key's icon.
    pub enter_action: EnterAction,
    /// `true` when the field holds sentences: the keyboard opens with
    /// Shift on when the field is empty or its text ends a sentence.
    /// `false` (a name, a search, a number) always opens in lower case.
    pub auto_capitalize: bool,
    /// The field holds a secret (a password field, whether or not its text
    /// is shown now): the keyboard offers no voice input, as on the phone.
    pub secure: bool,
    /// The field wants word suggestions in the strip above the keys (and,
    /// with them, autocorrect): `true` for plain text, `false` for what
    /// isn't prose (a name, a formula, a part number), whose strip stays
    /// blank at the same height. A secure field never gets suggestions or
    /// the strip whatever this says.
    pub autocorrect: bool,
}

impl TextInputHints {
    /// A one-line prose field: Enter finishes it (check mark), letters open
    /// in lower case, as the phone does for a plain text box, and words are
    /// suggested and autocorrected.
    pub const SINGLE_LINE: Self = Self {
        enter_action: EnterAction::Done,
        auto_capitalize: false,
        secure: false,
        autocorrect: true,
    };
    /// Multi-line prose: Enter starts a new line, sentences start with a
    /// capital, and words are suggested and autocorrected.
    pub const MULTI_LINE: Self = Self {
        enter_action: EnterAction::Newline,
        auto_capitalize: true,
        secure: false,
        autocorrect: true,
    };
}

impl Default for TextInputHints {
    /// What a text widget that says nothing about itself gets:
    /// [`TextInputHints::MULTI_LINE`] with `autocorrect` off. Only a widget
    /// that says it holds prose gets English suggestions and corrections; a
    /// sheet cell or a formula box gets the blank strip row.
    fn default() -> Self {
        Self {
            autocorrect: false,
            ..Self::MULTI_LINE
        }
    }
}
