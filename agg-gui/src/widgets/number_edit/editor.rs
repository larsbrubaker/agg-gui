//! What a [`NumberEdit`](super::NumberEdit) does with its field: reading and
//! writing the value, the commit and the step.
//!
//! It is shared (`Rc`) by the box, which runs it on the field's events, and the
//! field, which runs it on what a screen reader asks
//! ([`AccessOwner`](crate::widgets::text_field::AccessOwner), `access.rs`): such
//! a request reaches the field alone, and has to end in the same code.

use std::cell::{Cell, RefCell};

use super::state::NumberState;
use super::{CommitCallback, NumberCommit};
use crate::widgets::TextField;

pub(super) struct NumberEditor {
    pub(super) state: RefCell<NumberState>,
    /// Set by the field's `on_edit_complete`; the commit runs after the
    /// field's event returns, where the field can be written.
    pub(super) commit_pending: Cell<bool>,
    pub(super) arrow_stepping: Cell<bool>,
    pub(super) on_edit_complete: RefCell<Option<CommitCallback>>,
    /// The box's hover text, which names it to a screen reader when the app
    /// gave no name; kept up to date by its layout.
    pub(super) tooltip: RefCell<Option<String>>,
}

impl NumberEditor {
    pub(super) fn new(state: NumberState) -> Self {
        Self {
            state: RefCell::new(state),
            commit_pending: Cell::new(false),
            arrow_stepping: Cell::new(true),
            on_edit_complete: RefCell::new(None),
            tooltip: RefCell::new(None),
        }
    }

    /// See [`NumberEdit::set_value`](super::NumberEdit::set_value).
    pub(super) fn set_value(&self, field: &mut TextField, value: f64) {
        let new_value = self.state.borrow().validate_range(value);
        let old_text = field.text();
        let old_readable = self.state.borrow().reads_as_number(&old_text);
        let current = self.state.borrow_mut().read_value(&old_text);
        let text = {
            let mut st = self.state.borrow_mut();
            st.last_value = new_value;
            st.format_value(new_value)
        };
        field.set_text(text.as_str());
        // C#: when the text could not be read, the caret goes to the end
        // of the number that replaced it.
        if new_value == current && !old_readable {
            field.set_cursor_position(text.chars().count());
        }
    }

    /// See [`NumberEdit::commit`](super::NumberEdit::commit).
    pub(super) fn commit(&self, field: &mut TextField) {
        let text = field.text();
        let (readable, expression) = {
            let st = self.state.borrow();
            let expression = st.allow_expression_entry && text.trim_start().starts_with('=');
            (st.commit_is_readable(&text), expression)
        };
        if !readable {
            let last = self.state.borrow().last_value;
            self.set_value(field, last);
        } else if !expression {
            // Reading the value decides where it came from, and writing it
            // back clears that; hold the parsed entry across the write so the
            // text the user actually typed is still readable to the commit.
            let committed_value = self.state.borrow_mut().read_value(&text);
            let committed_parsed = self.state.borrow().last_parsed_text.clone();
            self.set_value(field, committed_value);
            self.state.borrow_mut().last_parsed_text = committed_parsed;
        }
        field.mark_text_committed();
        // Every branch leaves the committed value as the last good one (an
        // expression leaves the previous one standing); reading the text
        // again here would clear the parsed entry just kept.
        let commit = NumberCommit {
            value: self.state.borrow().last_value,
            text: field.text(),
            last_parsed_text: self.state.borrow().last_parsed_text.clone(),
        };
        let callback = self.on_edit_complete.borrow_mut().take();
        if let Some(mut cb) = callback {
            cb(&commit);
            *self.on_edit_complete.borrow_mut() = Some(cb);
        }
    }

    /// Run the commit the field asked for, if it did.
    pub(super) fn commit_if_asked(&self, field: &mut TextField) {
        if self.commit_pending.take() {
            self.commit(field);
            crate::animation::request_draw();
        }
    }

    /// Up / Down: C# `Value = Value ± increment; OnEditComplete`, on text
    /// the box can read. An empty or whitespace-only box steps its last good
    /// value, the one Enter or focus loss would put back. Other text it
    /// cannot read (a number still being typed such as `"-"`, `"."` or
    /// `"-."`, letters, a half-typed parser entry such as `"2i"`, an
    /// expression) would step from the error value and commit a number
    /// nobody typed, so the step does nothing there: no commit, and the text
    /// stays as typed to keep editing. Returns whether it stepped.
    pub(super) fn step(&self, field: &mut TextField, up: bool) -> bool {
        let text = field.text();
        let value = if text.trim().is_empty() {
            self.state.borrow().last_value
        } else if self.state.borrow().step_is_readable(&text) {
            self.state.borrow_mut().read_value(&text)
        } else {
            return false;
        };
        let increment = self.state.borrow().increment;
        self.commit_value(
            field,
            if up {
                value + increment
            } else {
                value - increment
            },
        );
        true
    }

    /// Set the value and commit it, leaving the whole of it selected, as a
    /// number spinner does: a digit typed next replaces it, and the next Up /
    /// Down steps on from it (writing the text put the caret at the start,
    /// where a digit would go in front of the number).
    pub(super) fn commit_value(&self, field: &mut TextField, value: f64) {
        self.set_value(field, value);
        self.commit(field);
        field.select_all();
    }

    /// Whether Up / Down step the value now: stepping on, field editable.
    pub(super) fn steps_on_arrows(&self, field: &TextField) -> bool {
        self.arrow_stepping.get() && !field.read_only
    }
}
