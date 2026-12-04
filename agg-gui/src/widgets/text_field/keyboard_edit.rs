//! What [`TextField`] tells and does for the on-screen keyboard's word
//! suggestions: its hints, the word before its caret, and the one-edit
//! word replacement a strip tap or an autocorrect asks for
//! (`widgets/on_screen_keyboard/strip.rs`, `autocorrect.rs`). The `Widget`
//! impl (`widget_impl.rs`) delegates here.

use super::*;

impl TextField {
    /// The field's [`TextInputHints`](crate::widgets::on_screen_keyboard::TextInputHints):
    /// a password field is secure even while its text is revealed, and never
    /// suggests or corrects words; neither does a field with a completion
    /// list ([`with_text_suggestions`](Self::with_text_suggestions)), which
    /// completes the app's own names (an expression, a cell) that English
    /// words would only get in the way of.
    pub(super) fn keyboard_input_hints(
        &self,
    ) -> crate::widgets::on_screen_keyboard::TextInputHints {
        crate::widgets::on_screen_keyboard::TextInputHints {
            secure: self.password_mode,
            autocorrect: self.keyboard_hints.autocorrect
                && !self.password_mode
                && self.suggestions.is_none(),
            ..self.keyboard_hints
        }
    }

    /// The word before the caret, the next character and whether nothing
    /// is selected, read in place ([`Widget::caret_word`]).
    pub(super) fn keyboard_caret_word(&self) -> Option<crate::widget::CaretWord> {
        let st = self.edit.borrow();
        let (lo, hi) = (st.cursor.min(st.anchor), st.cursor.max(st.anchor));
        Some(crate::widget::CaretWord {
            word: crate::widgets::on_screen_keyboard::word_before_caret(st.text.get(..lo)?)
                .to_string(),
            next: st.text.get(hi..).and_then(|t| t.chars().next()),
            collapsed: lo == hi,
        })
    }

    /// Put `text` in place of the `bytes` before a collapsed caret as one
    /// undo step ([`Widget::replace_before_caret`]), then do what an edit by
    /// the user is followed by: the touch selection handles update and an
    /// open completion list refilters. `false` when nothing changed (read
    /// only, a selection, or the field's filters refused the text), so the
    /// keyboard can type the separator alone.
    pub(super) fn keyboard_replace_before_caret(&mut self, bytes: usize, text: &str) -> bool {
        let caret = self.cursor_pos();
        let Some(start) = caret.checked_sub(bytes) else {
            return false;
        };
        if self.read_only || self.has_selection() {
            return false;
        }
        // A one-line field's text: copied once per tap, to tell a refused
        // edit (nothing changed) from a made one.
        let old = self.edit.borrow().text.clone();
        self.replace_range(start, bytes, text);
        if self.edit.borrow().text == old {
            return false;
        }
        let event = Event::TextInput {
            text: text.to_string(),
        };
        crate::widgets::touch_selection::after_event(self, &event);
        self.suggest_after_edit();
        true
    }
}
