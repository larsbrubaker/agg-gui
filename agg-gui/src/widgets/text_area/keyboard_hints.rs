//! What [`TextArea`] tells the on-screen keyboard about itself: multi-line
//! sentences, and whether it wants word suggestions and autocorrect
//! (`widgets/on_screen_keyboard/strip.rs`, `autocorrect.rs`), which an app
//! turns off for text that isn't prose. A read-only area asks for no
//! autocorrect (`read_only.rs`).

use super::*;

impl TextArea {
    /// Show the on-screen keyboard's word suggestions (and, with them,
    /// autocorrect) while typing here. On by default; turn it off for
    /// multi-line text that isn't prose (code, a list of part numbers). Its
    /// strip then stays blank at the same height.
    pub fn with_autocorrect(mut self, on: bool) -> Self {
        self.autocorrect = on;
        self
    }

    /// The hints the `Widget` impl reports: multi-line text, with
    /// suggestions as [`with_autocorrect`](Self::with_autocorrect) says.
    pub(super) fn keyboard_hints(&self) -> crate::widgets::on_screen_keyboard::TextInputHints {
        crate::widgets::on_screen_keyboard::TextInputHints {
            autocorrect: self.autocorrect && !self.read_only,
            ..crate::widgets::on_screen_keyboard::TextInputHints::MULTI_LINE
        }
    }
}
