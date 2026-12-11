//! [`TextRevision`]: a cheap stand-in for the text a text widget shows, for
//! [`App`](super::App) to remember after every input event without copying
//! the text (`app/focus_change.rs`).
//!
//! `App` remembers the focused widget's text and selection after each key,
//! text input, press, release and drag, so a rebuilt widget showing the same
//! text carries on with the same selection. Copying the text each time costs
//! a copy of the whole buffer per keystroke in a large file. A widget whose
//! text lives in a shared [`TextEditState`] hands out a revision instead (see
//! [`Widget::text_input_revision`](super::Widget::text_input_revision)): the
//! buffer and its content epoch. While the epoch is unchanged the buffer
//! still holds the remembered text, so it can be compared later, once, when
//! a replacement needs it.
//!
//! The epoch is what tells: a write to the buffer that does not bump it
//! ([`TextEditState::note_text_change`]) is not seen. A write that bumps it
//! after the text was remembered makes the remembered text unknown, and it
//! then counts as different from any replacement's (the replacement keeps
//! what its `FocusGained` gave it).

use std::cell::RefCell;
use std::rc::Rc;

use super::Widget;
use crate::widgets::text_field_core::TextEditState;

/// A text widget's committed text at one moment, as its shared buffer and
/// that buffer's content epoch (see the module header).
#[derive(Clone)]
pub struct TextRevision {
    buffer: Rc<RefCell<TextEditState>>,
    epoch: u64,
}

impl TextRevision {
    /// The text `buffer` holds now. Hand it out only while the widget's
    /// committed text is the buffer's whole text (no input-method
    /// composition shown in it).
    pub fn new(buffer: Rc<RefCell<TextEditState>>) -> Self {
        let epoch = buffer.borrow().epoch;
        Self { buffer, epoch }
    }

    /// Whether `widget`'s committed text is the text this revision stands
    /// for: `false` when that text is unknown because the buffer was
    /// written since. A widget on the same buffer at the same epoch answers
    /// without its text being copied or compared.
    pub(crate) fn same_text_as(&self, widget: &dyn Widget) -> bool {
        let Ok(buffer) = self.buffer.try_borrow() else {
            return false;
        };
        if buffer.epoch != self.epoch {
            return false;
        }
        if let Some(other) = widget.text_input_revision() {
            if Rc::ptr_eq(&other.buffer, &self.buffer) && other.epoch == self.epoch {
                return true;
            }
        }
        widget.text_input_value().as_deref() == Some(buffer.text.as_str())
    }
}
