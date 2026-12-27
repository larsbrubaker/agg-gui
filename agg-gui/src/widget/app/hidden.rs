//! What the pointer had to do with a widget that is hidden: its press and its
//! hover end with it, as the focus does (`App::drop_unreachable_focus`).
//!
//! The holder of the pointer capture hears [`Event::MouseCaptureLost`], as
//! when the window loses activation (`activation.rs`) and for the same reason:
//! a release would click a button nobody sees, or commit a drag. The button is
//! still down, though, and its release will come. It goes to nobody: what
//! stands in the hidden widget's place was never pressed, and some widgets go
//! by the release alone. Moves until then are a hover like any other.
//!
//! A widget that hides itself as it is clicked is not concerned: the release
//! that clicks it has ended its capture.
//!
//! [`Event::MouseCaptureLost`]: crate::event::Event::MouseCaptureLost

use super::tree_paths::path_hidden;
use crate::event::MouseButton;
use crate::widget::App;

impl App {
    /// End the press and the hover of a widget that is no longer visible. Run
    /// by `App::layout`, after the focus has left it.
    pub(super) fn end_hidden_pointer(&mut self) {
        let captured = self.captured.as_deref();
        if captured.is_some_and(|path| path_hidden(self.root.as_ref(), path)) {
            self.ownerless_buttons = crate::event::held_mouse_buttons();
            self.cancel_pointer_capture();
        }
        self.drop_hidden_hover();
    }

    /// Whether the release of `button` ends a press whose widget was hidden,
    /// and so goes to nobody. Asked once per release.
    pub(super) fn take_ownerless(&mut self, button: MouseButton) -> bool {
        let before = self.ownerless_buttons.len();
        self.ownerless_buttons.retain(|b| *b != button);
        self.ownerless_buttons.len() != before
    }
}
